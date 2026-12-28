//! The methods' bodies (`pdm_protocol::methods`): each takes the
//! server, the [`crate::auth::Caller`] and the method's params and answers
//! its result, whether the call came over the WebSocket or HTTP
//! ([`crate::dispatch`]). Every change writes its event in its own
//! transaction ([`crate::events::emit`]), last before committing.

pub mod admin;
pub mod bend_tables;
pub mod bom;
pub mod bookmarks;
pub mod entity_templates;
pub mod interfaces;
pub mod items;
pub mod lifecycle;
pub mod materials;
pub mod me;
pub mod outputs;
pub mod part_numbers;
pub mod property_templates;
pub mod search;
pub mod sheet_library;
pub mod store;
