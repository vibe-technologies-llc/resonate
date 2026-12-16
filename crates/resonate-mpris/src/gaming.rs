use std::{mem::ManuallyDrop, thread, time::Duration};

use crate::{
    BusOp, Error, Result,
    blocking::{Connection, Proxy, connection, fdo::DBusProxy},
};

const SERVICE: &str = "com.feralinteractive.GameMode";
const PATH: &str = "/com/feralinteractive/GameMode";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const PROPERTIES_CHANGED: &str = "PropertiesChanged";
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
const RECONNECTED_AFTER: Duration = Duration::from_secs(10);

pub fn watch_game_mode() -> Result<()> {
    thread::Builder::new()
        .name("resonate-game-mode".into())
        .spawn(|| {
            loop {
                let connected = connection::Builder::session()
                    .and_then(|builder| builder.method_timeout(ANSWERS_WITHIN).build());

                match connected {
                    Ok(connection) => {
                        if let Err(source) = follow(&connection) {
                            let error = Error::bus(BusOp::Listen, source);

                            tracing::debug!(%error, "GameMode stopped being followed");
                        }
                    }

                    Err(source) => {
                        let error = Error::bus(BusOp::Connect, source);

                        tracing::debug!(%error, "GameMode is not reachable");
                    }
                }

                resonate_core::gaming::report(false);
                thread::sleep(RECONNECTED_AFTER);
            }
        })
        .map(drop)
        .map_err(|_| Error::ThreadStopped)
}

fn follow(connection: &Connection) -> zbus::Result<()> {
    let bus = DBusProxy::new(connection)?;
    let properties = Proxy::new(connection, SERVICE, PATH, PROPERTIES)?;
    let mut counts = ManuallyDrop::new(properties.receive_signal(PROPERTIES_CHANGED)?);
    let mut owners = ManuallyDrop::new(bus.receive_name_owner_changed_of(SERVICE)?);

    loop {
        resonate_core::gaming::report(active_on(connection)?);

        if counts.next_with(&mut owners).is_none() {
            return Ok(());
        }
    }
}

fn active_on(connection: &Connection) -> zbus::Result<bool> {
    let bus = DBusProxy::new(connection)?;

    if !bus.name_has_owner(SERVICE.try_into()?)? {
        return Ok(false);
    }

    let game = Proxy::new(connection, SERVICE, PATH, SERVICE)?;
    let status: i32 = game.call("QueryStatus", &(std::process::id() as i32,))?;
    Ok(matches!(status, 1 | 2))
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicI32, AtomicUsize, Ordering},
        },
        time::Instant,
    };

    use super::*;
    use crate::blocking::block_on;

    struct Game {
        status: Arc<AtomicI32>,
        asked: Arc<AtomicUsize>,
    }

    #[zbus::interface(name = "com.feralinteractive.GameMode")]
    impl Game {
        fn query_status(&self, pid: i32) -> i32 {
            assert_eq!(pid, std::process::id() as i32);

            self.asked.fetch_add(1, Ordering::Relaxed);
            self.status.load(Ordering::Relaxed)
        }

        #[zbus(property)]
        fn client_count(&self) -> i32 {
            self.status.load(Ordering::Relaxed).max(0)
        }
    }

    fn serve(status: &Arc<AtomicI32>, asked: &Arc<AtomicUsize>) -> Connection {
        let game = Game {
            status: Arc::clone(status),
            asked: Arc::clone(asked),
        };

        connection::Builder::session()
            .and_then(|builder| builder.name(SERVICE))
            .and_then(|builder| builder.serve_at(PATH, game))
            .and_then(|builder| builder.build())
            .expect("the test GameMode service starts")
    }

    fn session_without_a_game_mode() -> Option<Connection> {
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;

        let client = Connection::session().expect("the session bus connects");
        let bus = DBusProxy::new(&client).expect("the bus answers");
        let owned = bus
            .name_has_owner(SERVICE.try_into().expect("a service name"))
            .expect("the owner reads");

        (!owned).then_some(client)
    }

    fn becomes(active: bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);

        while Instant::now() < deadline {
            if resonate_core::gaming::is_active() == active {
                return true;
            }

            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn an_absent_idle_active_or_registered_game_mode_is_read_from_the_bus() {
        let Some(client) = session_without_a_game_mode() else {
            return;
        };

        assert!(!active_on(&client).expect("an absent daemon is inactive"));

        let status = Arc::new(AtomicI32::new(0));
        let server = serve(&status, &Arc::new(AtomicUsize::new(0)));

        for (value, active) in [(0, false), (1, true), (2, true), (-1, false)] {
            status.store(value, Ordering::Relaxed);

            assert_eq!(active_on(&client).expect("the status reads"), active);
        }

        server.close().expect("the service stops");

        assert!(!active_on(&client).expect("a stopped daemon is inactive"));
    }

    #[test]
    fn a_game_starting_or_ending_is_reported_from_its_signal_and_a_vanished_daemon_ends_it() {
        let Some(client) = session_without_a_game_mode() else {
            return;
        };

        let status = Arc::new(AtomicI32::new(0));
        let watched = client.clone();
        let following = thread::spawn(move || follow(&watched));

        assert!(becomes(false));

        let asked = Arc::new(AtomicUsize::new(0));
        let server = serve(&status, &asked);
        let game = server
            .object_server()
            .interface::<_, Game>(PATH)
            .expect("the game is served");

        status.store(1, Ordering::Relaxed);
        block_on(game.get().client_count_changed(game.signal_emitter()))
            .expect("the change is signalled");

        assert!(becomes(true));

        status.store(0, Ordering::Relaxed);
        block_on(game.get().client_count_changed(game.signal_emitter()))
            .expect("the change is signalled");

        assert!(becomes(false));

        status.store(2, Ordering::Relaxed);
        block_on(game.get().client_count_changed(game.signal_emitter()))
            .expect("the change is signalled");

        assert!(becomes(true));

        let asked_so_far = asked.load(Ordering::Relaxed);

        thread::sleep(Duration::from_millis(2500));

        assert_eq!(asked.load(Ordering::Relaxed), asked_so_far);

        server.close().expect("the service stops");

        assert!(becomes(false));

        client.close().expect("the client closes");
        following
            .join()
            .expect("the watch returns")
            .expect("a closed connection ends the watch");
        resonate_core::gaming::report(false);
    }
}
