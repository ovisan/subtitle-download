use crate::error::{Error, Result};
use std::io::Read;
use std::process::{Child, Output};
use std::thread::{self, JoinHandle};

pub(crate) fn read_limited<R: Read>(mut reader: R, max_bytes: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        if count > max_bytes.saturating_sub(bytes.len()) {
            return Err(Error::InputTooLarge { max_bytes });
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    Ok(bytes)
}

fn join_reader(handle: JoinHandle<Result<Vec<u8>>>) -> Result<Vec<u8>> {
    match handle.join() {
        Ok(result) => result,
        Err(_) => Err(Error::msg("Command output reader panicked")),
    }
}

pub(crate) fn wait_capped(mut child: Child, max_output_bytes: usize) -> Result<Output> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| Error::msg("Command stdout was not captured"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| Error::msg("Command stderr was not captured"))?;
    let stdout_reader = thread::spawn(move || read_limited(stdout, max_output_bytes));
    let stderr_reader = thread::spawn(move || read_limited(stderr, max_output_bytes));

    let status = child.wait();
    let stdout = join_reader(stdout_reader);
    let stderr = join_reader(stderr_reader);
    Ok(Output {
        status: status?,
        stdout: stdout?,
        stderr: stderr?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::process::{Child, Command, Stdio};

    #[test]
    fn read_limited_accepts_input_at_the_limit() {
        let bytes = read_limited(Cursor::new(b"1234".to_vec()), 4).unwrap();
        assert_eq!(bytes, b"1234");
    }

    #[test]
    fn read_limited_rejects_input_over_the_limit() {
        let err = read_limited(Cursor::new(b"12345".to_vec()), 4).unwrap_err();
        assert!(err.to_string().contains('4'));
    }

    fn spawn_overflow_writer() -> Child {
        let mut command = Command::new(if cfg!(windows) { "powershell" } else { "sh" });
        if cfg!(windows) {
            command.args(["-NoProfile", "-Command", "[Console]::Out.Write('12345')"]);
        } else {
            command.args(["-c", "printf 12345"]);
        }
        command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    #[test]
    fn wait_capped_bounds_command_output() {
        let err = wait_capped(spawn_overflow_writer(), 4).unwrap_err();
        assert!(err.to_string().contains('4'));
    }
}
