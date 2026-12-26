use std::io::{self, IsTerminal, Write};

use crossterm::event::{self, Event};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

struct RawModeGuard;

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
    }
}

/// 显示“请按任意键继续. . .”并等待任意键。
/// 如果标准输入不是交互式终端（例如被重定向），退回到等待一行输入或 EOF。
pub fn wait_for_any_key(prompt: &str) -> io::Result<()> {
    let mut stdout = io::stdout();
    write!(stdout, "{prompt}")?;
    stdout.flush()?;

    if io::stdin().is_terminal() && enable_raw_mode().is_ok() {
        let _guard = RawModeGuard;
        loop {
            if let Event::Key(_) = event::read()? {
                break;
            }
        }
    } else {
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
    }

    writeln!(stdout)?;
    stdout.flush()
}
