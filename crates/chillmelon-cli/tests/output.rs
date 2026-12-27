use std::io;
use std::process::{Command, Stdio};

fn check(args: &[&str], sink: impl Into<Stdio>, expected: i32) {
  let mut command = Command::new(env!("CARGO_BIN_EXE_chillmelon"));
  command.args(args);
  if args == ["invalid"] {
    command.stderr(sink);
  } else {
    command.stdout(sink);
  }
  let result = command.output().unwrap();
  assert_eq!(result.status.code(), Some(expected), "{args:?}: {result:?}");
  assert!(result.stderr.is_empty() && result.stdout.is_empty());
}

#[test]
fn closed_pipe_keeps_command_status() {
  for (args, status) in [
    (&["--help"][..], 0),
    (&["--version", "--json"], 0),
    (&["invalid"], 2),
    (&["invalid", "--json"], 2),
  ] {
    let (reader, writer) = io::pipe().unwrap();
    drop(reader);
    check(args, writer, status);
  }
}

#[cfg(target_os = "linux")]
#[test]
fn full_device_preserves_command_errors() {
  for (args, status) in [
    (&["--help"][..], 1),
    (&["--version", "--json"], 1),
    (&["invalid"], 2),
    (&["invalid", "--json"], 2),
  ] {
    let full = std::fs::OpenOptions::new()
      .write(true)
      .open("/dev/full")
      .unwrap();
    check(args, full, status);
  }
}
