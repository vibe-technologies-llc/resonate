use gpui::Context;
use resonate_core::{MediaLocation, Span, ZoneId};
use resonate_engine::{Command, QueueItem, Unclaimed};

use super::RootView;
use crate::{
    models::{Notice, Streamed},
    toast, words,
};

impl RootView {
    pub(super) fn follow_what_arrives(&mut self, streamed: Vec<Streamed>, cx: &mut Context<Self>) {
        for each in streamed {
            match each {
                Streamed::Began { at, zone } => self.play_what_arrives(at, zone, cx),
                Streamed::Kept { from, at } => Self::follow_where_it_was_kept(from, at, cx),

                Streamed::Stopped {
                    from,
                    title,
                    let_go,
                } => {
                    let queued = Self::take_out_of_every_queue(&from, cx);

                    if queued && !let_go {
                        toast::tell(
                            Notice::Trouble(words::toast::stopped_arriving(title.as_str())),
                            cx,
                        );
                    }
                }
            }
        }
    }

    fn play_what_arrives(&mut self, at: MediaLocation, zone: ZoneId, cx: &mut Context<Self>) {
        self.act_on_the_zone(zone, cx, |this, cx| {
            this.library
                .update(cx, |library, _| library.set_playing_playlist(None));
            this.send(
                Command::Load {
                    items: vec![QueueItem::whole(Unclaimed::beside(&[]).mint(), at)],
                    start_at: 0,
                    autoplay: true,
                },
                cx,
            );
            cx.notify();
        });
    }

    fn follow_where_it_was_kept(from: MediaLocation, at: MediaLocation, cx: &Context<Self>) {
        let zones = Self::zones(cx);

        for zone in zones.listed() {
            let moved = Command::Relocate(vec![(from.clone(), at.clone())]);

            if let Err(error) = zone.player.send(moved) {
                tracing::warn!(%error, zone = %zone.id, "a song that landed was not followed to where it is kept");
            }
        }
    }

    fn take_out_of_every_queue(from: &MediaLocation, cx: &Context<Self>) -> bool {
        let zones = Self::zones(cx);
        let mut queued = false;

        for zone in zones.listed() {
            let rows = zone.player.queued();
            let stopped: Vec<Span> = rows
                .rows
                .iter()
                .enumerate()
                .filter(|(_, item)| item.location == *from)
                .map(|(row, _)| Span::one(row))
                .collect();

            if stopped.is_empty() {
                continue;
            }

            queued = true;

            let removed = zone
                .player
                .send_if_the_queue_is_still(rows.revision, Command::RemoveAll(stopped));

            if let Err(error) = removed {
                tracing::warn!(%error, zone = %zone.id, "a song that stopped arriving stays in a queue that moved");
            }
        }
        queued
    }
}
