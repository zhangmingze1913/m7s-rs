//! Out-of-process runner for the C-ABI dynamic plugin.
//! Wire format: u32 LE length frames, status as i32 LE.

use std::io::{Read, Write};

fn read_frame(input: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    input.read_exact(&mut len)?;
    let mut data = vec![0u8; u32::from_le_bytes(len) as usize];
    input.read_exact(&mut data)?;
    Ok(data)
}

fn write_frame(out: &mut impl Write, data: &[u8]) -> std::io::Result<()> {
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(data)?;
    out.flush()
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("M7S_PLUGIN_PATH").ok());
    let Some(path) = path else {
        let _ = write_frame(&mut std::io::stdout(), &(-1i32).to_le_bytes());
        std::process::exit(2);
    };
    // Never recurse into process mode from inside the runner.
    unsafe {
        std::env::set_var("M7S_PLUGIN_SANDBOX", "0");
    }
    let plugin = match m7s_rs::dynamic::DynamicPlugin::load_in_process(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("plugin runner load failed: {e:#}");
            let _ = write_frame(&mut std::io::stdout(), &(-1i32).to_le_bytes());
            std::process::exit(1);
        }
    };
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    if write_frame(&mut stdout, plugin.name().as_bytes()).is_err() {
        return;
    }
    loop {
        let Ok(input) = read_frame(&mut stdin) else {
            break;
        };
        match plugin.transform(&input) {
            Some(output) => {
                if write_frame(&mut stdout, &(output.len() as i32).to_le_bytes()).is_err()
                    || write_frame(&mut stdout, &output).is_err()
                {
                    break;
                }
            }
            None => {
                if write_frame(&mut stdout, &(-1i32).to_le_bytes()).is_err() {
                    break;
                }
            }
        }
    }
}
