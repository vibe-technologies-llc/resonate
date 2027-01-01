#![allow(dead_code)]
#![allow(
    clippy::collapsible_if,
    clippy::large_enum_variant,
    clippy::map_identity,
    clippy::needless_question_mark,
    clippy::while_let_loop
)]

mod auth;
mod client;
mod error;
pub mod fetch;
pub mod fmp4;
mod fps;
mod key_source;
pub mod link;
mod login;
pub mod manifest;
pub mod model;
mod provider;
mod quality;
mod radio;
mod shim;
mod stations;
mod stored;
mod stream;
mod tagged;
mod web_keys;
mod web_token;

pub use auth::{
    AuthError, Outcome, PendingTwoFactor, PhoneNumber, SignIn, SignedIn, catalog_storefront,
    fps::ContentKey, provision::ProvisioningReport,
};
pub use client::{AMP_HOST, AppleClient, BROWSER_AGENT, ClientConfig, PUBLIC_HOST, token_expiry};
pub use error::{Error, Result};
pub use key_source::{FpsKeySource, KeySource};
pub use login::{
    PasswordSignIn, begin_password_sign_in, default_session_path, finish_password_sign_in,
    provision_device_state, refresh_session, sign_in_with_cookie, signed_session,
};
pub use model::{
    AlbumResource, ArtistResource, ArtworkUrl, LyricsBody, PlaylistResource, ResourceList,
    SearchResponseBody, SongResource, StationFormat, StationResource,
};
pub use provider::AppleMusic;
pub use quality::{AudioFormat, ChannelLayout, Codec, SampleKind, SourceQuality};
pub use stored::{Session, SessionStore};
pub use stream::{HlsReader, StreamPlan, open_stream};
