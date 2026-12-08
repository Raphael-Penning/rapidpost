//! Postman Collection v2.0/v2.1 and environment JSON import/export.
//! IMPLEMENTED BY WORKER — signatures are fixed.
use crate::model::{Collection, Environment};

pub fn import_collection(_json: &str) -> Result<Collection, String> {
    todo!()
}

/// Export as Postman Collection v2.1 JSON (pretty-printed).
pub fn export_collection(_c: &Collection) -> String {
    todo!()
}

pub fn import_environment(_json: &str) -> Result<Environment, String> {
    todo!()
}

pub fn export_environment(_e: &Environment) -> String {
    todo!()
}
