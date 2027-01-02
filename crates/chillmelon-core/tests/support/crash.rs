use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub fn interrupt(command: &mut Command, marker: &'static str) -> String {
  let mut child = command
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let stdout = child.stdout.take().unwrap();
  let (sender, receiver) = mpsc::channel();
  let reader = std::thread::Builder::new().spawn(move || {
    for line in BufReader::new(stdout).lines() {
      if let Some((_, payload)) = line.unwrap().split_once(marker) {
        let _ = sender.send(payload.to_owned());
        break;
      }
    }
  });
  let ready = receiver.recv_timeout(Duration::from_secs(30));
  let killed = child.kill();
  // EOF also releases the barrier if termination failed.
  if killed.is_err() {
    drop(child.stdin.take());
  }
  let start = Instant::now();
  let status = loop {
    if let Some(status) = child.try_wait().unwrap() {
      break status;
    }
    assert!(
      start.elapsed() < Duration::from_secs(10),
      "writer did not exit"
    );
    std::thread::sleep(Duration::from_millis(10));
  };
  killed.expect("cannot terminate writer");
  let payload = ready.expect("writer did not reach its barrier");
  reader.unwrap().join().unwrap();
  #[cfg(unix)]
  assert_eq!(
    std::os::unix::process::ExitStatusExt::signal(&status),
    Some(9)
  );
  #[cfg(windows)]
  assert_eq!(status.code(), Some(1));
  payload
}
