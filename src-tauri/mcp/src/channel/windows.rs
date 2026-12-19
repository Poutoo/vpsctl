use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;
use std::time::Duration;

use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_SUCCESS, HANDLE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::IN_USE;

pub type ClientStream = NamedPipeClient;
pub type ServerStream = NamedPipeServer;

fn pipe_name(sid: &str, instance: &str) -> String {
    format!(r"\\.\pipe\atlas-vps-mcp-{sid}{instance}")
}

/// SID du compte qui exécute le processus, sous forme texte (`S-1-5-…`).
fn current_sid() -> io::Result<String> {
    // SAFETY : jeton du processus courant fermé avant de sortir ; tampon
    // aligné sur 8 octets pour TOKEN_USER, rempli par GetTokenInformation.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
        let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast::<c_void>(),
            len,
            &mut len,
        );
        let error = io::Error::last_os_error();
        CloseHandle(token);
        if ok == 0 {
            return Err(error);
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        sid_to_string(user.User.Sid)
    }
}

/// # Safety
/// `sid` doit désigner un SID valide.
unsafe fn sid_to_string(sid: PSID) -> io::Result<String> {
    let mut wide: *mut u16 = null_mut();
    if ConvertSidToStringSidW(sid, &mut wide) == 0 {
        return Err(io::Error::last_os_error());
    }
    let len = (0..).take_while(|&i| *wide.add(i) != 0).count();
    let text = String::from_utf16_lossy(std::slice::from_raw_parts(wide, len));
    LocalFree(wide.cast());
    Ok(text)
}

/// Descripteur de sécurité « propriétaire et seul autorisé : le compte ».
struct OwnerOnly(PSECURITY_DESCRIPTOR);

// SAFETY : le descripteur n'est que lu après sa création, puis libéré une fois.
unsafe impl Send for OwnerOnly {}
unsafe impl Sync for OwnerOnly {}

impl OwnerOnly {
    fn new(sid: &str) -> io::Result<Self> {
        let sddl: Vec<u16> = format!("O:{sid}D:P(A;;GA;;;{sid})")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY : chaîne terminée par zéro ; descripteur libéré par Drop.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(descriptor))
    }
}

impl Drop for OwnerOnly {
    fn drop(&mut self) {
        // SAFETY : alloué par ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(self.0) };
    }
}

pub struct Listener {
    name: String,
    descriptor: OwnerOnly,
    next: NamedPipeServer,
}

impl Listener {
    pub fn bind() -> io::Result<Self> {
        let sid = current_sid()?;
        let descriptor = OwnerOnly::new(&sid)?;
        let name = pipe_name(&sid, &super::instance());
        let next = create(&name, &descriptor, true).map_err(|error| {
            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
                io::Error::new(io::ErrorKind::AddrInUse, IN_USE)
            } else {
                error
            }
        })?;
        Ok(Self {
            name,
            descriptor,
            next,
        })
    }

    /// Relais suivant ; une nouvelle instance du tube attend aussitôt.
    pub async fn accept(&mut self) -> io::Result<ServerStream> {
        self.next.connect().await?;
        let fresh = create(&self.name, &self.descriptor, false)?;
        Ok(std::mem::replace(&mut self.next, fresh))
    }
}

fn create(name: &str, descriptor: &OwnerOnly, first: bool) -> io::Result<NamedPipeServer> {
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY : attributs valides pendant l'appel ; le descripteur vit autant
    // que le Listener.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                name,
                (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}

/// Connexion au tube du compte, après vérification de son propriétaire.
pub async fn connect() -> io::Result<ClientStream> {
    let sid = current_sid()?;
    let name = pipe_name(&sid, &super::instance());
    let mut tries = 0;
    let client = loop {
        match ClientOptions::new().open(&name) {
            Ok(client) => break client,
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && tries < 20 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(error) => return Err(error),
        }
    };
    if owner_sid(&client)? != sid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "canal ouvert par un autre compte",
        ));
    }
    Ok(client)
}

fn owner_sid(pipe: &NamedPipeClient) -> io::Result<String> {
    let mut owner: PSID = null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY : poignée valide du tube ouvert ; descripteur libéré après lecture.
    unsafe {
        let status = GetSecurityInfo(
            pipe.as_raw_handle(),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let sid = sid_to_string(owner);
        LocalFree(descriptor);
        sid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn the_account_sid_names_the_pipe() {
        let sid = current_sid().unwrap();
        assert!(sid.starts_with("S-1-"));
        assert_eq!(
            pipe_name(&sid, ""),
            format!(r"\\.\pipe\atlas-vps-mcp-{sid}")
        );
        assert_eq!(
            pipe_name(&sid, "-e2e"),
            format!(r"\\.\pipe\atlas-vps-mcp-{sid}-e2e")
        );
    }

    // Tube réel du compte : un seul test l'ouvre, pour ne pas croiser une
    // instance d'Atlas lancée sur le poste (il est alors ignoré).
    #[tokio::test]
    async fn the_relay_reaches_the_listener_and_a_second_listener_is_refused() {
        let Ok(mut listener) = Listener::bind() else {
            return;
        };
        let second = Listener::bind().err().expect("seconde instance refusée");
        assert_eq!(second.kind(), io::ErrorKind::AddrInUse);

        let accept = tokio::spawn(async move {
            let mut server = listener.accept().await.unwrap();
            let mut byte = [0u8; 1];
            server.read_exact(&mut byte).await.unwrap();
            byte[0]
        });
        let mut client = connect().await.unwrap();
        client.write_all(&[42]).await.unwrap();
        assert_eq!(accept.await.unwrap(), 42);
    }
}
