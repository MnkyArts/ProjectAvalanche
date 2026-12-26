use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ssx_files::newer::Syntax;
use zeroize::Zeroizing;

use crate::error::AuthError;
use crate::id_token::{is_name, is_sub};
use crate::issuer::Issuer;
use crate::token::is_token;

pub const SESSION_FOLDER: &str = "ridernet";
pub const SESSION_FILE: &str = "session.json";
pub const SESSION_FORMAT: i64 = 1;
pub(crate) const MAX_SESSION_BYTES: u64 = 64 * 1024;
const MAX_ISSUER_BYTES: usize = 512;
const MAX_CLIENT_BYTES: usize = 128;

pub fn session_path(app_folder: &Path) -> PathBuf {
    app_folder.join(SESSION_FOLDER).join(SESSION_FILE)
}

pub(crate) fn options() -> ssx_files::Options {
    ssx_files::Options::owner_only()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: i64,
    issuer: String,
    client_id: String,
    refresh_token: String,
    sub: String,
    name: String,
}

pub(crate) struct Session {
    pub issuer: String,
    pub client_id: String,
    pub refresh_token: Zeroizing<String>,
    pub sub: String,
    pub name: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("issuer", &self.issuer).finish_non_exhaustive()
    }
}

impl Session {
    pub fn is_for(&self, issuer: &Issuer) -> bool {
        self.issuer == issuer.url() && self.client_id == ssx_core::ridernet::CLIENT_ID
    }

    pub fn parse(bytes: &[u8]) -> Result<Session, AuthError> {
        Syntax::Json.check(bytes, SESSION_FORMAT).map_err(AuthError::Newer)?;
        let damaged = |why: &str| AuthError::File(format!("{SESSION_FILE} is damaged ({why}); sign in again"));
        let file: File = serde_json::from_slice(bytes).map_err(|_| damaged("it does not read as format 1"))?;
        let file = Zeroizing::new(file);
        if file.format != SESSION_FORMAT {
            return Err(damaged("another format number"));
        }
        if file.issuer.is_empty() || file.issuer.len() > MAX_ISSUER_BYTES || file.issuer.chars().any(char::is_control) {
            return Err(damaged("its issuer"));
        }
        if file.client_id.is_empty()
            || file.client_id.len() > MAX_CLIENT_BYTES
            || !file.client_id.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(damaged("its client id"));
        }
        if !is_token(&file.refresh_token) {
            return Err(damaged("its token"));
        }
        if !is_sub(&file.sub) || !is_name(&file.name) {
            return Err(damaged("its account"));
        }
        Ok(Session {
            issuer: file.issuer.clone(),
            client_id: file.client_id.clone(),
            refresh_token: Zeroizing::new(file.refresh_token.clone()),
            sub: file.sub.clone(),
            name: file.name.clone(),
        })
    }

    pub fn to_bytes(&self) -> Result<Zeroizing<Vec<u8>>, AuthError> {
        let file = Zeroizing::new(File {
            format: SESSION_FORMAT,
            issuer: self.issuer.clone(),
            client_id: self.client_id.clone(),
            refresh_token: self.refresh_token.to_string(),
            sub: self.sub.clone(),
            name: self.name.clone(),
        });
        let mut bytes = Zeroizing::new(
            serde_json::to_vec_pretty(&*file).map_err(|e| AuthError::File(format!("{SESSION_FILE} not made: {e}")))?,
        );
        bytes.push(b'\n');
        Ok(bytes)
    }
}

impl zeroize::Zeroize for File {
    fn zeroize(&mut self) {
        self.refresh_token.zeroize();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub id: String,
    pub name: String,
}

pub(crate) fn read(path: &Path) -> Result<Option<Session>, AuthError> {
    use std::io::Read as _;
    let file = match ssx_files::open_plain(path) {
        Ok(Some(file)) => file,
        Ok(None) => return Err(AuthError::File(format!("{SESSION_FILE} is not a plain file; sign in again"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(MAX_SESSION_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| AuthError::File(ssx_core::text::located(&path.to_string_lossy(), e).to_string()))?;
    if bytes.len() as u64 > MAX_SESSION_BYTES {
        return Err(AuthError::File(format!("{SESSION_FILE} is larger than {MAX_SESSION_BYTES} bytes; sign in again")));
    }
    Session::parse(&bytes).map(Some)
}

pub fn stored(app_folder: &Path, issuer: &Issuer) -> Result<Option<Stored>, AuthError> {
    Ok(read(&session_path(app_folder))?
        .filter(|s| s.is_for(issuer))
        .map(|s| Stored { id: s.sub.clone(), name: s.name.clone() }))
}

pub(crate) fn remove_held(path: &Path) -> Result<(), AuthError> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(AuthError::File(ssx_core::text::located(&path.to_string_lossy(), e).to_string())),
    }
    match path.parent() {
        Some(folder) => ssx_files::sync_folder(folder).map_err(AuthError::from),
        None => Ok(()),
    }
}
