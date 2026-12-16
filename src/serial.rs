//! Serial port sessions: the settings of one port (`SerialConfig`), how they
//! are written in the session line, the list of ports this PC has, and
//! opening a port for the terminal.

use std::time::Duration;

/// The speed the editor starts with: the most common speed of consoles of
/// routers, switches and boards.
pub const DEFAULT_BAUD: u32 = 115200;

/// The speeds the editor offers. Any other speed can still be typed.
pub const BAUD_RATES: [u32; 12] = [300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

/// How long the reader waits for a byte before it looks whether the tab was
/// closed. Short, so a closed tab gives the port back quickly.
pub const READ_TIMEOUT_MS: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    None,
    Odd,
    Even,
}

impl Parity {
    pub const ALL: [Parity; 3] = [Parity::None, Parity::Odd, Parity::Even];

    pub fn label(self) -> &'static str {
        match self {
            Parity::None => "없음",
            Parity::Odd => "홀수",
            Parity::Even => "짝수",
        }
    }

    /// The letter used in the session line and in "8N1".
    pub fn key(self) -> char {
        match self {
            Parity::None => 'N',
            Parity::Odd => 'O',
            Parity::Even => 'E',
        }
    }

    pub fn from_key(k: &str) -> Parity {
        match k.trim().to_ascii_uppercase().as_str() {
            "O" => Parity::Odd,
            "E" => Parity::Even,
            _ => Parity::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    None,
    /// XON/XOFF.
    Software,
    /// RTS/CTS.
    Hardware,
}

impl Flow {
    pub const ALL: [Flow; 3] = [Flow::None, Flow::Software, Flow::Hardware];

    pub fn label(self) -> &'static str {
        match self {
            Flow::None => "없음",
            Flow::Software => "XON/XOFF",
            Flow::Hardware => "RTS/CTS",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Flow::None => "none",
            Flow::Software => "xonxoff",
            Flow::Hardware => "rtscts",
        }
    }

    pub fn from_key(k: &str) -> Flow {
        match k.trim().to_ascii_lowercase().as_str() {
            "xonxoff" => Flow::Software,
            "rtscts" => Flow::Hardware,
            _ => Flow::None,
        }
    }
}

/// The settings of one serial port session.
#[derive(Clone, Debug, PartialEq)]
pub struct SerialConfig {
    /// The port's name, e.g. "COM3".
    pub port: String,
    pub baud: u32,
    /// 5..=8.
    pub data_bits: u8,
    pub parity: Parity,
    /// 1 or 2.
    pub stop_bits: u8,
    pub flow: Flow,
}

impl SerialConfig {
    pub fn new(port: &str) -> SerialConfig {
        SerialConfig {
            port: port.to_string(),
            baud: DEFAULT_BAUD,
            data_bits: 8,
            parity: Parity::None,
            stop_bits: 1,
            flow: Flow::None,
        }
    }

    /// "COM3 115200 8N1", shown in the session list and on the start screen.
    pub fn display(&self) -> String {
        let mut s = format!("{} {} {}{}{}", self.port, self.baud, self.data_bits, self.parity.key(), self.stop_bits);
        if self.flow != Flow::None {
            s.push(' ');
            s.push_str(self.flow.label());
        }
        s
    }

    /// The fields of the session line, in order:
    /// port, speed, data bits, parity, stop bits, flow control.
    pub fn fields(&self) -> Vec<String> {
        vec![
            self.port.clone(),
            self.baud.to_string(),
            self.data_bits.to_string(),
            self.parity.key().to_string(),
            self.stop_bits.to_string(),
            self.flow.key().to_string(),
        ]
    }

    /// Reads the fields written by `fields`. Missing or bad values fall back
    /// to the defaults, so an older or hand-edited line still opens.
    pub fn from_fields(f: &[String]) -> SerialConfig {
        let get = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
        let mut c = SerialConfig::new(get(0).trim());
        if let Ok(b) = get(1).trim().parse::<u32>() {
            if b > 0 {
                c.baud = b;
            }
        }
        if let Ok(d) = get(2).trim().parse::<u8>() {
            if (5..=8).contains(&d) {
                c.data_bits = d;
            }
        }
        c.parity = Parity::from_key(get(3));
        if get(4).trim() == "2" {
            c.stop_bits = 2;
        }
        c.flow = Flow::from_key(get(5));
        c
    }

    /// Checks the settings before they are saved or a port is opened.
    pub fn check(&self) -> Result<(), String> {
        let port = self.port.trim();
        if port.is_empty() {
            return Err("시리얼 포트를 선택하세요.".into());
        }
        if port.chars().any(|c| c.is_whitespace() || c == '%' || c == ';') {
            return Err("포트 이름이 올바르지 않습니다. 예: COM3".into());
        }
        if self.baud == 0 {
            return Err("속도(baud)를 입력하세요.".into());
        }
        Ok(())
    }

    /// Opens the port. The port reads with a short timeout, so the reader can
    /// notice that the tab was closed.
    pub fn open(&self) -> Result<Box<dyn serialport::SerialPort>, String> {
        self.check()?;
        let data_bits = match self.data_bits {
            5 => serialport::DataBits::Five,
            6 => serialport::DataBits::Six,
            7 => serialport::DataBits::Seven,
            _ => serialport::DataBits::Eight,
        };
        let parity = match self.parity {
            Parity::None => serialport::Parity::None,
            Parity::Odd => serialport::Parity::Odd,
            Parity::Even => serialport::Parity::Even,
        };
        let stop_bits = if self.stop_bits == 2 { serialport::StopBits::Two } else { serialport::StopBits::One };
        let flow = match self.flow {
            Flow::None => serialport::FlowControl::None,
            Flow::Software => serialport::FlowControl::Software,
            Flow::Hardware => serialport::FlowControl::Hardware,
        };
        serialport::new(device_path(self.port.trim()), self.baud)
            .data_bits(data_bits)
            .parity(parity)
            .stop_bits(stop_bits)
            .flow_control(flow)
            .timeout(Duration::from_millis(READ_TIMEOUT_MS))
            .open()
            .map_err(|e| open_error(&self.port, &e))
    }
}

/// Windows reaches COM10 and up only through the device path `\\.\COM10`;
/// the short name works for COM1..COM9 only. The device path works for all.
fn device_path(port: &str) -> String {
    if cfg!(windows) && !port.starts_with(r"\\") {
        format!(r"\\.\{port}")
    } else {
        port.to_string()
    }
}

/// The reason a port could not be opened, in words the user can act on.
fn open_error(port: &str, e: &serialport::Error) -> String {
    let text = e.to_string();
    // Windows reports a missing port and a port in use the same way (and in
    // the language of Windows), so the list of ports tells the two apart.
    if matches!(e.kind(), serialport::ErrorKind::NoDevice) {
        let exists = available_ports().iter().any(|p| p.name.eq_ignore_ascii_case(port.trim()));
        if exists {
            format!("{port} 포트를 다른 프로그램(또는 다른 탭)이 쓰고 있습니다. 그 프로그램을 닫고 다시 연결하세요.")
        } else {
            format!("{port} 포트를 찾을 수 없습니다. 장치가 연결되어 있는지, 포트 이름이 맞는지 확인하세요.")
        }
    } else {
        format!("{port} 포트를 열 수 없습니다: {text}")
    }
}

/// One port this PC has, for the editor's drop-down.
#[derive(Clone, Debug, PartialEq)]
pub struct PortInfo {
    pub name: String,
    /// What the port is, e.g. the USB adapter's product name; may be empty.
    pub about: String,
}

/// The serial ports this PC has now, sorted by number (COM2 before COM10).
pub fn available_ports() -> Vec<PortInfo> {
    let mut ports: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let about = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => u.product.or(u.manufacturer).unwrap_or_else(|| "USB".into()),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                serialport::SerialPortType::PciPort => "PCI".into(),
                serialport::SerialPortType::Unknown => String::new(),
            };
            PortInfo { name: p.port_name, about }
        })
        .collect();
    ports.sort_by_key(|p| port_order(&p.name));
    ports.dedup_by(|a, b| a.name == b.name);
    ports
}

/// Sort key of a port name: "COM2" before "COM10".
pub fn port_order(name: &str) -> (String, u32) {
    let digits = name.trim_start_matches(|c: char| !c.is_ascii_digit());
    let prefix = &name[..name.len() - digits.len()];
    (prefix.to_ascii_uppercase(), digits.parse().unwrap_or(u32::MAX))
}

/// "COM3 — USB Serial Port", shown in the port drop-downs.
pub fn port_label(p: &PortInfo) -> String {
    if p.about.is_empty() {
        p.name.clone()
    } else {
        format!("{} — {}", p.name, p.about)
    }
}

/// The speed field: a drop-down of the usual speeds and a number box for any
/// other speed. Returns true when the speed changed.
pub fn baud_combo(ui: &mut egui::Ui, id: &str, baud: &mut u32) -> bool {
    let before = *baud;
    egui::ComboBox::from_id_salt(id).selected_text(baud.to_string()).width(90.0).show_ui(ui, |ui| {
        for b in BAUD_RATES {
            ui.selectable_value(baud, b, b.to_string());
        }
    });
    ui.add(egui::DragValue::new(baud).range(1..=4_000_000).speed(100.0))
        .on_hover_text("목록에 없는 속도는 여기에 직접 입력합니다");
    *baud != before
}

/// "COM3" or "COM3:9600" typed into the quick connect box: the port and the
/// speed (the default speed when none is given). Only COM names count, so a
/// server name never reads as a port.
pub fn parse_quick(text: &str) -> Option<(String, u32)> {
    let t = text.trim();
    let (port, baud) = match t.split_once(':') {
        Some((p, b)) => (p, Some(b)),
        None => (t, None),
    };
    let up = port.to_ascii_uppercase();
    let num = up.strip_prefix("COM")?;
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) || num.parse::<u32>().ok()? == 0 {
        return None;
    }
    let baud = match baud {
        Some(b) => b.trim().parse::<u32>().ok().filter(|b| *b > 0)?,
        None => DEFAULT_BAUD,
    };
    Some((up, baud))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_settings_round_trip_through_the_fields() {
        let c = SerialConfig {
            port: "COM12".into(),
            baud: 9600,
            data_bits: 7,
            parity: Parity::Even,
            stop_bits: 2,
            flow: Flow::Hardware,
        };
        assert_eq!(SerialConfig::from_fields(&c.fields()), c);
        assert_eq!(c.display(), "COM12 9600 7E2 RTS/CTS");
    }

    #[test]
    fn bad_serial_fields_fall_back_to_the_defaults() {
        let f: Vec<String> = ["COM3", "fast", "9", "?", "3"].iter().map(|s| s.to_string()).collect();
        assert_eq!(SerialConfig::from_fields(&f), SerialConfig::new("COM3"));
        assert_eq!(SerialConfig::new("COM3").display(), "COM3 115200 8N1");
    }

    #[test]
    fn serial_settings_are_checked() {
        assert!(SerialConfig::new("").check().is_err());
        assert!(SerialConfig::new("COM 3").check().is_err());
        assert!(SerialConfig { baud: 0, ..SerialConfig::new("COM3") }.check().is_err());
        assert!(SerialConfig::new("COM3").check().is_ok());
    }

    #[test]
    fn ports_sort_by_their_number() {
        let mut names = vec!["COM10", "COM2", "COM1"];
        names.sort_by_key(|n| port_order(n));
        assert_eq!(names, ["COM1", "COM2", "COM10"]);
    }

    #[test]
    fn quick_connect_reads_com_names_only() {
        assert_eq!(parse_quick("com3"), Some(("COM3".into(), DEFAULT_BAUD)));
        assert_eq!(parse_quick("COM10:9600"), Some(("COM10".into(), 9600)));
        assert_eq!(parse_quick("COM3:fast"), None);
        assert_eq!(parse_quick("COM"), None);
        assert_eq!(parse_quick("COM0"), None);
        assert_eq!(parse_quick("compute01"), None);
        assert_eq!(parse_quick("203.0.113.10"), None);
    }

    #[test]
    fn a_port_that_does_not_exist_gives_a_clear_error() {
        let e = SerialConfig::new("COM250").open().err().expect("COM250 should not exist");
        assert!(e.contains("COM250"), "{e}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_ports_are_opened_by_their_device_path() {
        assert_eq!(device_path("COM10"), r"\\.\COM10");
        assert_eq!(device_path(r"\\.\COM3"), r"\\.\COM3");
    }
}
