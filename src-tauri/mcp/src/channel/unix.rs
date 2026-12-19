use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

use super::IN_USE;

pub type ClientStream = UnixStream;
pub type ServerStream = UnixStream;

const DIR: &str = "atlas-vps";
const SOCKET: &str = "mcp";

fn uid() -> u32 {
    // SAFETY : getuid n'échoue jamais.
    unsafe { libc::getuid() }
}

fn socket_path(runtime_dir: Option<String>, instance: &str) -> io::Result<PathBuf> {
    let base = runtime_dir
        .filter(|dir| dir.starts_with('/'))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "XDG_RUNTIME_DIR absent : le canal local ne peut pas être créé.",
            )
        })?;
    Ok(Path::new(&base)
        .join(DIR)
        .join(format!("{SOCKET}{instance}.sock")))
}

fn runtime_dir() -> Option<String> {
    std::env::var("XDG_RUNTIME_DIR").ok()
}

/// Dossier du canal : créé en `0700`, ou existant à condition d'être un
/// vrai dossier du compte, fermé aux autres.
fn private_dir(dir: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        Err(_) => {}
    }
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} n'est pas un dossier privé du compte.", dir.display()),
        ));
    }
    Ok(())
}

fn same_account(stream: &UnixStream) -> io::Result<()> {
    if stream.peer_cred()?.uid() != uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "canal ouvert par un autre compte",
        ));
    }
    Ok(())
}

pub struct Listener {
    path: PathBuf,
    inner: UnixListener,
}

impl Listener {
    pub fn bind() -> io::Result<Self> {
        Self::bind_at(socket_path(runtime_dir(), &super::instance())?)
    }

    fn bind_at(path: PathBuf) -> io::Result<Self> {
        private_dir(path.parent().expect("dossier du canal"))?;
        if fs::symlink_metadata(&path).is_ok() {
            if std::os::unix::net::UnixStream::connect(&path).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, IN_USE));
            }
            // Reste d'une instance arrêtée brutalement.
            fs::remove_file(&path)?;
        }
        let inner = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(Self { path, inner })
    }

    /// Relais suivant ; un pair d'un autre compte est écarté.
    pub async fn accept(&mut self) -> io::Result<ServerStream> {
        loop {
            let (stream, _) = self.inner.accept().await?;
            if same_account(&stream).is_ok() {
                return Ok(stream);
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub async fn connect() -> io::Result<ClientStream> {
    connect_at(&socket_path(runtime_dir(), &super::instance())?).await
}

async fn connect_at(path: &Path) -> io::Result<ClientStream> {
    let stream = UnixStream::connect(path).await?;
    same_account(&stream)?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atlas-mcp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_socket_lives_under_xdg_runtime_dir() {
        assert_eq!(
            socket_path(Some("/run/user/1000".into()), "").unwrap(),
            PathBuf::from("/run/user/1000/atlas-vps/mcp.sock")
        );
        assert_eq!(
            socket_path(Some("/run/user/1000".into()), "-e2e").unwrap(),
            PathBuf::from("/run/user/1000/atlas-vps/mcp-e2e.sock")
        );
        assert!(socket_path(None, "").is_err());
        assert!(socket_path(Some("relatif".into()), "").is_err());
    }

    #[tokio::test]
    async fn private_socket_one_instance_stale_socket_replaced() {
        let base = temp_dir("canal");
        let path = base.join(DIR).join(SOCKET);
        let mut listener = Listener::bind_at(path.clone()).unwrap();
        let dir_mode = fs::metadata(base.join(DIR)).unwrap().mode() & 0o777;
        let socket_mode = fs::metadata(&path).unwrap().mode() & 0o777;
        assert_eq!((dir_mode, socket_mode), (0o700, 0o600));

        let mut client = connect_at(&path).await.unwrap();
        let mut server = listener.accept().await.unwrap();
        client.write_all(&[7]).await.unwrap();
        let mut byte = [0u8; 1];
        server.read_exact(&mut byte).await.unwrap();
        assert_eq!(byte[0], 7);

        // Après l'échange : la sonde de `bind_at` resterait sinon la première
        // connexion acceptée.
        let second = Listener::bind_at(path.clone()).err().unwrap();
        assert_eq!(second.kind(), io::ErrorKind::AddrInUse);
        drop(listener);

        // Socket restée après un arrêt brutal : remplacée.
        let stale = std::os::unix::net::UnixListener::bind(&path).unwrap();
        drop(stale);
        assert!(Listener::bind_at(path).is_ok());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_dir_open_to_others_is_refused() {
        let base = temp_dir("ouvert");
        let dir = base.join(DIR);
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(Listener::bind_at(dir.join(SOCKET)).is_err());
        let _ = fs::remove_dir_all(base);
    }
}
