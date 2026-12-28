//! Questions et réponses entre deux programmes de Lucarne : un tube nommé, une ligne dans chaque sens.
//! Par défaut, Windows n'y laisse écrire que la même personne : sans question, personne d'autre n'obtient de réponse.
use crate::{services::spawn, state::S};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::FromRawHandle},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE},
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, FlushFileBuffers,
            PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
        },
        System::{
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
            },
            RemoteDesktop::ProcessIdToSessionId,
        },
    },
    core::HSTRING,
};

/// Un tube par session ouverte : deux personnes sur le même PC ont chacune leur barre.
fn name() -> String {
    let mut n = 0;
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &mut n);
    }
    format!(r"\\.\pipe\lucarne-{n}")
}
/// Attend les questions, sans rien consommer entre deux.
pub(super) fn listen(s: &S) {
    let s = s.clone();
    serve(&name(), move |q| crate::errand::answer(&s, q))
}
fn serve(name: &str, answer: impl Fn(&str) -> String + Clone + Send + 'static) {
    let path = HSTRING::from(name);
    // Le premier tube doit être le nôtre : un autre programme ne peut pas avoir pris le nom d'avance.
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        let h = unsafe {
            CreateNamedPipeW(
                &path,
                PIPE_ACCESS_DUPLEX | first,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                1 << 16,
                1 << 16,
                0,
                None,
            )
        };
        if h.is_invalid() {
            eprintln!("lucarne : les assistants IA ne pourront pas joindre la barre");
            return;
        }
        first = FILE_FLAGS_AND_ATTRIBUTES(0);
        if let Err(e) = unsafe { ConnectNamedPipe(h, None) }
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            unsafe {
                let _ = CloseHandle(h);
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        // Chacun à part : un programme qui se tait ne retient pas les autres.
        let (raw, answer) = (h.0 as isize, answer.clone());
        spawn("demande", move || {
            let mut f = unsafe { File::from_raw_handle(raw as *mut _) };
            let mut q = String::new();
            if BufReader::new((&f).take(1 << 20)).read_line(&mut q).is_ok() && !q.is_empty() {
                let _ = writeln!(f, "{}", answer(q.trim_end()));
                unsafe {
                    let _ = FlushFileBuffers(HANDLE(raw as *mut _));
                    let _ = DisconnectNamedPipe(HANDLE(raw as *mut _));
                }
            }
        });
    }
}
/// Pose une question à l'instance en cours. Rien si aucune ne tourne, ou si elle tarde.
pub fn ask(line: &str) -> Option<String> {
    ask_at(&name(), line)
}
fn ask_at(name: &str, line: &str) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (name, line) = (name.to_owned(), line.replace(['\r', '\n'], " "));
    spawn("question", move || {
        let _ = tx.send(talk(&name, &line));
    });
    rx.recv_timeout(Duration::from_secs(4)).ok()?
}
fn talk(name: &str, line: &str) -> Option<String> {
    for _ in 0..40 {
        // La barre peut savoir qui demande, sans pouvoir agir à sa place.
        match OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(name)
        {
            Ok(mut f) => {
                writeln!(f, "{line}").ok()?;
                let mut r = String::new();
                BufReader::new(f).read_line(&mut r).ok()?;
                return Some(r.trim_end().into()).filter(|r: &String| !r.is_empty());
            }
            // Entre deux clients, le tube suivant met un instant à s'ouvrir.
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn questions_et_reponses() {
        let n = format!(r"\\.\pipe\lucarne-essai-{}", std::process::id());
        assert!(ask_at(&n, "personne").is_none());
        let m = n.clone();
        spawn("essai", move || serve(&m, |q| format!("reçu {q}")));
        std::thread::sleep(Duration::from_millis(300));
        let long = "é".repeat(100_000);
        assert_eq!(ask_at(&n, &long), Some(format!("reçu {long}")));
        // Un programme qui se branche et se tait ne bloque personne.
        let mute = OpenOptions::new().read(true).write(true).open(&n);
        let all: Vec<_> = (0..8)
            .map(|i| {
                let n = n.clone();
                std::thread::spawn(move || ask_at(&n, &i.to_string()))
            })
            .collect();
        for (i, t) in all.into_iter().enumerate() {
            assert_eq!(t.join().unwrap(), Some(format!("reçu {i}")))
        }
        drop(mute);
    }
}
