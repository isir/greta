//! Stands for Greta's Python scripts in the tests, as the core starts them:
//!     fake_script -u <script> <port>
//! Connects to the port, reads what it is sent line by line, and says on its error output what that was. To each line
//! but `STOP` it answers on its output with the next part of `<name of the script>.txt` in the folder that
//! `FAKE_SCRIPT` names (parts are separated by `--`), or without that folder with the line itself. The line `exit`,
//! sent or as an answer, ends it, and so does the end of the connection, unless it is busy: the answer `busy` never
//! comes. With the answer `leave` it ends the connection and goes on.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [unbuffered, script, port] = args.as_slice() else {
        panic!("{args:?}");
    };
    assert_eq!(unbuffered, "-u");
    let script = Path::new(script);
    assert!(script.is_file(), "no {}", script.display());
    let name = script.file_stem().unwrap().to_str().unwrap();
    // In one piece, since other programs write there too.
    let say = |what: &str| {
        let line = format!("fake_script: {name} {what}\n");
        std::io::stderr().write_all(line.as_bytes()).unwrap();
    };
    say(&format!("is {}", std::process::id()));
    let answers = std::env::var_os("FAKE_SCRIPT").map(|folder| {
        let file = PathBuf::from(folder).join(format!("{name}.txt"));
        std::fs::read_to_string(file).unwrap()
    });
    let mut answers = answers.as_deref().map(|text| text.split("--\n"));

    let stream = TcpStream::connect(("127.0.0.1", port.parse().unwrap())).unwrap();
    let mut lines = BufReader::new(stream);
    let mut line = Vec::new();
    while lines.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        // ISO-8859-1.
        let text: String = line.iter().map(|&byte| char::from(byte)).collect();
        let text = text.trim_end_matches(['\r', '\n']);
        say(&format!("got {text}"));
        let answer = match (&mut answers, text) {
            (_, "exit") => return,
            (_, "STOP") => String::new(),
            (Some(answers), _) => answers.next().unwrap_or_default().to_string(),
            (None, _) => format!("{text}\n"),
        };
        match answer.as_str() {
            "exit\n" => return,
            "busy\n" => std::thread::sleep(Duration::from_secs(1000)),
            "leave\n" => {
                drop(lines);
                std::thread::sleep(Duration::from_secs(1000));
                return;
            }
            _ => {}
        }
        let mut output = std::io::stdout();
        output.write_all(answer.as_bytes()).unwrap();
        output.flush().unwrap();
        line.clear();
    }
}
