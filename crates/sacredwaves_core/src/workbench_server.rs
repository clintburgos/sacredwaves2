use std::path::Path;

use crate::types::SculptError;

pub fn serve_workbench(_port: u16, _exports_dir: &Path) -> Result<(), SculptError> {
    todo!("Implementer C: std::net::TcpListener local workbench HTTP server")
}
