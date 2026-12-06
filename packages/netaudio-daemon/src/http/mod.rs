mod body;
pub mod caller;
mod connection;
pub mod devices;
pub mod documentation;
pub mod external_flows;
pub mod inventory;
pub mod journal;
pub mod managed;
pub mod origin;
pub mod presets;
mod response;
pub mod versioning;
mod visibility;
pub mod web;

pub use body::RequestBody;
pub use connection::{ConnectionContext, UnixPeer};
pub use response::ApiError;

pub const MAXIMUM_REQUEST_BYTES: usize = 8 * 1024 * 1024;
pub mod settings;
pub mod shure;
