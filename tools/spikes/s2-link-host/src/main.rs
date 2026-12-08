//! Spike S2 — host a direct link from Linux without losing the station link.
//!
//! The question this answers is ADR-0003's: can a Linux host keep `wlan0` connected while a
//! second link (soft AP or P2P group) serves the phone, and if so on which channel.
//!
//! Two halves, one of which is harmless:
//!
//! * `inspect` reads the radio, NetworkManager and polkit state and prints a verdict per
//!   route. It changes nothing and never touches the radio.
//! * `host` actually brings a link up. It refuses to run without `--sacrifice-wifi`, because
//!   on this hardware the no-privilege route takes `wlan0` over and the station link drops
//!   until teardown.
//!
//! `guard` measures station reachability while a link is up (ADR-0003 exit criterion 1) and
//! `teardown` cleans up after a killed run (exit criterion 4).
//!
//! This crate is standalone (see `Cargo.toml`): spike code is never imported by production
//! crates, and only `anyhow` is used so it builds from the workspace cache without a fetch.

use std::fs;
use std::io::Read;
use std::process::{Command, Output};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

/// The Wi-Fi interface this laptop has.
const IFACE: &str = "wlan0";
/// The phy `IFACE` belongs to, as `iw` names it.
const PHY: &str = "phy0";
/// NetworkManager connection profile the spike creates and removes.
const PROFILE: &str = "qurb-s2";
/// Extra interface a privileged two-interface run would need.
const AP_IFACE: &str = "ap0";
/// How long `host` waits for the AP to report itself up.
const AP_UP_TIMEOUT: Duration = Duration::from_secs(25);
/// How long teardown waits for the station link to come back.
const STATION_BACK_TIMEOUT: Duration = Duration::from_secs(30);

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("inspect") => cmd_inspect(&args[1..]),
        Some("plan") => cmd_plan(),
        Some("host") => cmd_host(&args[1..]),
        Some("teardown") => cmd_teardown(),
        Some("guard") => cmd_guard(&args[1..]),
        Some("-h") | Some("--help") | None => {
            usage();
            Ok(())
        }
        Some(other) => {
            usage();
            bail!("unknown subcommand {other:?}")
        }
    }
}

fn usage() {
    println!(
        "\
s2-link-host — spike S2 for Qurb (ADR-0003)

  inspect [--probe-privileges]   read radio, NM and polkit state; changes nothing
  plan                           print the exact commands each route would run
  host --route nm-hotspot        take wlan0 over and serve a soft AP
       [--keep]                  leave the link up instead of tearing it down
       [--sacrifice-wifi]        required: this route drops the station link
       [--ssid <name>] [--channel <n>]
  teardown                       remove the profile and restore the station link
  guard --target <ipv4> [--seconds N]
                                 ping continuously, report gaps (station still up?)

Nothing here needs root. `--route second-iface` (AP on ap0 while wlan0 stays a station)
needs ap0 to exist, which needs CAP_NET_ADMIN once — see the README."
    );
}

// ---------------------------------------------------------------- process helpers

fn run(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("could not run {program}"))
}

fn run_text(program: &str, args: &[&str]) -> Result<String> {
    let out = run(program, args)?;
    if !out.status.success() {
        bail!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_quiet(program: &str, args: &[&str]) {
    if let Ok(out) = run(program, args) {
        if !out.status.success() {
            eprintln!(
                "  (best effort) {program} {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
    }
}

/// Reads one field out of `nmcli`'s terse output, e.g. `GENERAL.STATE:100 (connected)`.
fn nmcli_field(iface: &str, field: &str) -> Option<String> {
    let text = run_text("nmcli", &["-t", "-f", field, "dev", "show", iface]).ok()?;
    for line in text.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if key == field {
                return Some(value.trim().to_string());
            }
        }
    }
    None
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    let idx = args.iter().position(|a| a == name)?;
    args.get(idx + 1).cloned()
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

// ---------------------------------------------------------------- radio parsing

/// One channel as `iw phy` reports it.
#[derive(Debug, Clone)]
struct Channel {
    num: u16,
    mhz: u32,
    band: u8,
    disabled: bool,
    /// `no IR`: the channel may not *initiate* a network, which is exactly what an AP does.
    no_ir: bool,
    radar: bool,
}

/// One `valid interface combinations` group, reduced to what S2 asks.
#[derive(Debug, Clone)]
struct Combo {
    has_managed: bool,
    has_ap: bool,
    has_p2p_go: bool,
    channels: u8,
}

/// Everything `inspect` needs from `iw phy`.
struct Phy {
    channels: Vec<Channel>,
    combos: Vec<Combo>,
    modes: Vec<String>,
}

impl Phy {
    fn read() -> Result<Self> {
        let text = run_text("iw", &["phy", PHY, "info"])?;
        Ok(Self {
            channels: parse_channels(&text),
            combos: parse_combos(&text),
            modes: parse_modes(&text),
        })
    }

    fn channel(&self, num: u16) -> Option<&Channel> {
        self.channels.iter().find(|c| c.num == num)
    }

    /// Channels the phy may initiate a network on, in the given band.
    fn ir_channels(&self, band: u8) -> Vec<&Channel> {
        self.channels
            .iter()
            .filter(|c| c.band == band && !c.disabled && !c.no_ir)
            .collect()
    }

    /// The combination that permits a station link and an AP at the same time.
    fn managed_plus_ap(&self) -> Option<&Combo> {
        self.combos
            .iter()
            .find(|c| c.has_managed && c.has_ap && !c.has_p2p_go)
            .or_else(|| self.combos.iter().find(|c| c.has_managed && c.has_ap))
    }

    /// The combination that permits a station link and a P2P group at the same time.
    fn managed_plus_p2p(&self) -> Option<&Combo> {
        self.combos.iter().find(|c| c.has_managed && c.has_p2p_go)
    }
}

fn parse_channels(text: &str) -> Vec<Channel> {
    let mut band: u8 = 0;
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Band ") {
            band = rest
                .split(':')
                .next()
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            continue;
        }
        // A channel line looks like: `* 2412.0 MHz [1] (22.0 dBm) (no IR)`.
        let Some(rest) = trimmed.strip_prefix("* ") else {
            continue;
        };
        if !rest.contains(" MHz [") {
            continue;
        }
        let Some(mhz) = rest
            .split('.')
            .next()
            .and_then(|m| m.trim().parse::<u32>().ok())
        else {
            continue;
        };
        let Some(open) = rest.find('[') else { continue };
        let Some(close) = rest[open..].find(']') else {
            continue;
        };
        let Some(num) = rest[open + 1..open + close].trim().parse::<u16>().ok() else {
            continue;
        };
        out.push(Channel {
            num,
            mhz,
            band,
            disabled: rest.contains("(disabled)"),
            no_ir: rest.contains("no IR"),
            radar: rest.contains("radar detection"),
        });
    }
    out
}

fn parse_modes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_modes = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Supported interface modes:") {
            in_modes = true;
            continue;
        }
        if in_modes {
            if let Some(mode) = trimmed.strip_prefix("* ") {
                out.push(mode.to_string());
            } else if !trimmed.is_empty() {
                in_modes = false;
            }
        }
    }
    out
}

fn parse_combos(text: &str) -> Vec<Combo> {
    let mut groups: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_combos = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("valid interface combinations:") {
            in_combos = true;
            continue;
        }
        if !in_combos {
            continue;
        }
        if trimmed.is_empty() {
            // Combinations are a contiguous block; the first blank line ends it.
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("* ") {
            if !current.is_empty() {
                groups.push(std::mem::take(&mut current));
            }
            current.push_str(rest);
            current.push(' ');
        } else if trimmed.starts_with("total") || trimmed.starts_with("#channels") {
            // Continuation line, e.g. `total <= 3, #channels <= 2`.
            current.push_str(trimmed);
            current.push(' ');
        } else {
            // Anything else (`HT Capability overrides:`, a bitrate line) is a new section,
            // and its `*` bullets are not interface combinations.
            break;
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }

    groups
        .iter()
        .map(|g| {
            let channels = g
                .split("#channels")
                .nth(1)
                .and_then(|tail| {
                    tail.split(|c: char| !c.is_ascii_digit())
                        .find(|s| !s.is_empty())
                })
                .and_then(|n| n.parse::<u8>().ok())
                .unwrap_or(0);
            Combo {
                has_managed: g.contains("managed"),
                has_ap: g.contains("AP"),
                has_p2p_go: g.contains("P2P-GO"),
                channels,
            }
        })
        .collect()
}

// ---------------------------------------------------------------- station + polkit

/// The station link as it is right now.
#[derive(Debug, Clone)]
struct Station {
    iface_type: String,
    channel: Option<u16>,
    mhz: Option<u32>,
    ssid: String,
    gateway: Option<String>,
    connection: Option<String>,
    up: bool,
}

impl Station {
    fn read() -> Result<Self> {
        let info = run_text("iw", &["dev", IFACE, "info"]).unwrap_or_default();
        let link = run_text("iw", &["dev", IFACE, "link"]).unwrap_or_default();

        let iface_type = info
            .lines()
            .find_map(|l| l.trim().strip_prefix("type "))
            .unwrap_or("unknown")
            .to_string();

        let mut channel = None;
        let mut mhz = None;
        for line in info.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("channel ") {
                channel = rest
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<u16>().ok());
                mhz = rest
                    .find('(')
                    .and_then(|open| rest[open + 1..].split_whitespace().next())
                    .and_then(|m| m.parse::<u32>().ok());
                break;
            }
        }

        let ssid = link
            .lines()
            .find_map(|l| l.trim().strip_prefix("SSID: "))
            .unwrap_or("(none)")
            .to_string();

        let up = link.contains("Connected to");

        let gateway = run_text("ip", &["route", "show", "default"])
            .ok()
            .and_then(|routes| {
                routes
                    .lines()
                    .find(|l| l.contains(IFACE))
                    .and_then(|l| l.split_whitespace().nth(2).map(str::to_string))
            });

        let connection = nmcli_field(IFACE, "GENERAL.CONNECTION");

        Ok(Self {
            iface_type,
            channel,
            mhz,
            ssid,
            gateway,
            connection,
            up,
        })
    }
}

/// `allow_active` for a polkit action, read from the installed policy file.
///
/// This is how the spike answers "does a hotspot need a password" without triggering an
/// authentication dialog on the user's desktop.
fn polkit_allow_active(action: &str) -> Option<String> {
    let dir = fs::read_dir("/usr/share/polkit-1/actions").ok()?;
    for entry in dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.contains("NetworkManager") || !name.ends_with(".policy") {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Some(start) = text.find(&format!("id=\"{action}\"")) else {
            continue;
        };
        let rest = &text[start..];
        let defaults_at = rest.find("<defaults>")?;
        let defaults_end = rest[defaults_at..].find("</defaults>")? + defaults_at;
        let block = &rest[defaults_at..defaults_end];
        if let Some(at) = block.find("<allow_active>") {
            let tail = &block[at + "<allow_active>".len()..];
            if let Some(end) = tail.find("</allow_active>") {
                return Some(tail[..end].to_string());
            }
        }
        return None;
    }
    None
}

// ---------------------------------------------------------------- inspect

fn cmd_inspect(args: &[String]) -> Result<()> {
    let phy = Phy::read()?;
    let station = Station::read()?;
    let nm_version = run_text("nmcli", &["--version"]).unwrap_or_else(|_| "missing".into());
    let ap_capable = nmcli_field(IFACE, "WIFI-PROPERTIES.AP").unwrap_or_else(|| "unknown".into());
    let share_protected =
        polkit_allow_active("org.freedesktop.NetworkManager.wifi.share.protected");
    let share_open = polkit_allow_active("org.freedesktop.NetworkManager.wifi.share.open");
    let dnsmasq = Command::new("dnsmasq").arg("--version").output().is_ok();
    let ap_iface_exists = fs::metadata(format!("/sys/class/net/{AP_IFACE}")).is_ok();

    println!("== radio");
    println!(
        "  iface {IFACE}: type {} up={}",
        station.iface_type, station.up
    );
    match (station.channel, station.mhz) {
        (Some(ch), Some(mhz)) => println!(
            "  station channel: {ch} ({mhz} MHz), ssid {ssid:?}",
            ssid = station.ssid
        ),
        _ => println!("  station channel: unknown, ssid {:?}", station.ssid),
    }
    println!(
        "  gateway: {}",
        station.gateway.as_deref().unwrap_or("(none)")
    );
    println!("  interface modes: {}", phy.modes.join(", "));

    println!("\n== interface combinations");
    for (i, combo) in phy.combos.iter().enumerate() {
        println!(
            "  [{}] managed={} ap={} p2p-go={} channels<={}",
            i + 1,
            combo.has_managed,
            combo.has_ap,
            combo.has_p2p_go,
            combo.channels
        );
    }

    let ir24 = phy.ir_channels(1);
    let ir5 = phy.ir_channels(2);
    println!("\n== channels allowed to initiate (IR)");
    println!("  2.4 GHz: {}", describe(&ir24));
    println!("  5 GHz:   {}", describe(&ir5));

    println!("\n== privileges and tooling");
    println!("  NetworkManager: {}", nm_version.trim());
    println!("  WIFI-PROPERTIES.AP: {ap_capable}");
    println!(
        "  polkit wifi.share.protected allow_active: {}",
        share_protected.as_deref().unwrap_or("(not found)")
    );
    println!(
        "  polkit wifi.share.open allow_active:      {}",
        share_open.as_deref().unwrap_or("(not found)")
    );
    println!("  dnsmasq present: {dnsmasq} (NetworkManager serves DHCP with it)");
    println!("  {AP_IFACE} exists: {ap_iface_exists}");

    if has_flag(args, "--probe-privileges") {
        println!("\n== privilege probe (creates and removes {AP_IFACE})");
        match run(
            "iw",
            &["phy", PHY, "interface", "add", AP_IFACE, "type", "__ap"],
        ) {
            Ok(out) if out.status.success() => {
                println!("  created {AP_IFACE} without privileges");
                run_quiet("iw", &["dev", AP_IFACE, "del"]);
                println!("  removed it again");
            }
            Ok(out) => println!("  refused: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Err(err) => println!("  could not run iw: {err}"),
        }
    } else {
        println!("  (pass --probe-privileges to test creating {AP_IFACE} for real)");
    }

    verdict(
        &phy,
        &station,
        &ap_capable,
        share_protected.as_deref(),
        dnsmasq,
        ap_iface_exists,
    );
    Ok(())
}

/// Channel numbers with their frequency, marking channels that need radar detection (DFS).
fn describe(channels: &[&Channel]) -> String {
    if channels.is_empty() {
        return "(none)".to_string();
    }
    channels
        .iter()
        .map(|c| {
            format!(
                "{} ({} MHz{})",
                c.num,
                c.mhz,
                if c.radar { ", DFS" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn verdict(
    phy: &Phy,
    station: &Station,
    ap_capable: &str,
    share_protected: Option<&str>,
    dnsmasq: bool,
    ap_iface_exists: bool,
) {
    println!("\n== verdict");
    let combo = phy.managed_plus_ap();
    let p2p = phy.managed_plus_p2p();

    match (combo, station.channel) {
        (Some(c), Some(ch)) => {
            let ir_ok = phy
                .channel(ch)
                .map(|c| !c.disabled && !c.no_ir)
                .unwrap_or(false);
            println!(
                "  station + AP is allowed ({}), with #channels <= {} — so the AP must sit on the \
                 station's channel {ch}",
                if c.has_p2p_go {
                    "via the P2P/AP set"
                } else {
                    "as its own set"
                },
                c.channels
            );
            println!(
                "  channel {ch} may initiate an AP: {ir_ok}{}",
                if ir_ok {
                    String::new()
                } else {
                    format!(
                        " (flags: disabled={}, no_ir={})",
                        phy.channel(ch).map(|c| c.disabled).unwrap_or(false),
                        phy.channel(ch).map(|c| c.no_ir).unwrap_or(false)
                    )
                }
            );
            if c.channels == 1 {
                println!(
                    "  => a 5 GHz AP while the station is on {ch} is NOT possible on this phy; \
                     a 5 GHz AP needs the station itself on 149/153/157/161"
                );
            }
        }
        (Some(c), None) => println!(
            "  station + AP is allowed ({}), with #channels <= {}",
            if c.has_p2p_go {
                "via the P2P/AP set"
            } else {
                "as its own set"
            },
            c.channels
        ),
        (None, _) => {
            println!("  NO interface combination allows a station link and an AP together")
        }
    }

    if let Some(p) = p2p {
        println!(
            "  station + P2P-GO is allowed with #channels <= {} — a P2P group may use a channel \
             the station is not on",
            p.channels
        );
    }

    println!("\n  route nm-hotspot (no privileges):");
    println!(
        "    available: AP={ap_capable}, polkit allow_active={}, dnsmasq={dnsmasq}",
        share_protected.unwrap_or("(missing)")
    );
    println!(
        "    cost: NetworkManager puts {IFACE} itself into AP mode, so the station link drops \
         for the whole link lifetime"
    );

    println!("\n  route second-iface ({AP_IFACE} as AP, {IFACE} stays a station):");
    if ap_iface_exists {
        println!("    {AP_IFACE} exists — usable now");
    } else {
        println!(
            "    blocked without privileges: creating {AP_IFACE} needs CAP_NET_ADMIN \
             (`iw phy {PHY} interface add {AP_IFACE} type __ap` is refused for a normal user)"
        );
    }
}

// ---------------------------------------------------------------- plan

fn cmd_plan() -> Result<()> {
    let station = Station::read()?;
    let channel = station.channel.unwrap_or(0);
    let band = if (36..=177).contains(&channel) {
        "a"
    } else {
        "bg"
    };
    println!("Channel {channel} -> band {band} (the AP must match the station's channel).\n");

    println!("route nm-hotspot — no privileges, sacrifices {IFACE}:");
    println!("  nmcli device wifi hotspot ifname {IFACE} con-name {PROFILE} \\");
    println!("        ssid <ssid> band {band} channel {channel} password <43-char secret>");
    println!("  # NetworkManager runs dnsmasq for DHCP and reports 10.42.0.1/24 by default;");
    println!("  # the address is read back from NM, never assumed.");
    println!("  nmcli con down {PROFILE} && nmcli con delete {PROFILE}");
    println!("  nmcli con up <previous connection>   # restore the station link\n");

    println!("route second-iface — needs one privileged step, keeps {IFACE} online:");
    println!("  iw phy {PHY} interface add {AP_IFACE} type __ap        # CAP_NET_ADMIN, once");
    println!("  nmcli con add type wifi ifname {AP_IFACE} con-name {PROFILE} \\");
    println!("        ssid <ssid> 802-11-wireless.mode ap 802-11-wireless.band {band} \\");
    println!("        802-11-wireless.channel {channel} wifi-sec.key-mgmt wpa-psk \\");
    println!("        wifi-sec.psk <43-char secret> ipv4.method shared");
    println!("  nmcli con up {PROFILE}");
    println!("  # teardown: nmcli con down {PROFILE}; nmcli con delete {PROFILE}; iw dev {AP_IFACE} del\n");

    println!(
        "LINK_OFFER fields this fills (spec §9.2): kind=2 (soft AP), host=1, band={},",
        if band == "a" { 2 } else { 1 }
    );
    println!(
        "channel={channel}, ssid=<ssid>, secret=<43 base64url chars>, addr_hint=<NM IP4.ADDRESS>,"
    );
    println!("port=0 (no app endpoint in S2 — S3 supplies it), validity_s<=C61.");
    Ok(())
}

// ---------------------------------------------------------------- host

/// Removes the profile and restores the station link, on success and on failure alike.
///
/// `Drop` runs for every early return; a `SIGKILL`ed process skips it, which is what the
/// `teardown` subcommand is for (ADR-0003 exit criterion 4).
struct LinkGuard {
    previous: Option<String>,
    armed: bool,
}

impl LinkGuard {
    fn new(previous: Option<String>) -> Self {
        Self {
            previous,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for LinkGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        println!("\n== teardown");
        run_quiet("nmcli", &["con", "down", PROFILE]);
        run_quiet("nmcli", &["con", "delete", PROFILE]);
        if let Some(previous) = self.previous.clone() {
            run_quiet("nmcli", &["con", "up", &previous]);
        } else {
            run_quiet("nmcli", &["device", "connect", IFACE]);
        }
        let started = Instant::now();
        loop {
            if let Ok(station) = Station::read() {
                if station.up && station.iface_type == "managed" {
                    println!(
                        "  station back on channel {:?} after {:.1} s",
                        station.channel,
                        started.elapsed().as_secs_f32()
                    );
                    return;
                }
                if started.elapsed() > STATION_BACK_TIMEOUT {
                    eprintln!("  station did NOT come back within {STATION_BACK_TIMEOUT:?}");
                    return;
                }
            }
            sleep(Duration::from_millis(500));
        }
    }
}

/// 32 random bytes from `/dev/urandom`, encoded as 43 base64url characters (spec §9.2).
fn random_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")
        .context("opening /dev/urandom")?
        .read_exact(&mut bytes)
        .context("reading random bytes")?;
    Ok(base64url(&bytes))
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = ((chunk[0] as u32) << 16) | ((b1 as u32) << 8) | b2 as u32;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 63) as usize] as char);
        }
    }
    out
}

fn cmd_host(args: &[String]) -> Result<()> {
    let route = flag_value(args, "--route").unwrap_or_else(|| "nm-hotspot".to_string());
    let keep = has_flag(args, "--keep");
    let station = Station::read()?;

    if route == "second-iface" {
        if fs::metadata(format!("/sys/class/net/{AP_IFACE}")).is_err() {
            bail!(
                "route second-iface needs {AP_IFACE}, which does not exist and cannot be created \
                 without CAP_NET_ADMIN. Run `inspect --probe-privileges` to see the refusal, and \
                 see the README for the one privileged step this route needs."
            );
        }
        bail!(
            "route second-iface is not implemented in this spike revision yet; only nm-hotspot is"
        );
    }
    if route != "nm-hotspot" {
        bail!("unknown --route {route:?} (expected nm-hotspot or second-iface)");
    }

    let channel = match flag_value(args, "--channel") {
        Some(raw) => raw
            .parse::<u16>()
            .with_context(|| format!("--channel {raw:?} is not a number"))?,
        None => station
            .channel
            .context("station channel unknown; pass --channel explicitly")?,
    };
    let band = if (36..=177).contains(&channel) {
        "a"
    } else {
        "bg"
    };

    println!("== plan");
    println!("  route: nm-hotspot ({IFACE} becomes the AP, station link goes down)");
    println!(
        "  current station: {IFACE} {} channel {:?} ssid {:?}",
        station.iface_type, station.channel, station.ssid
    );
    println!("  target channel: {channel} (band {band})");
    println!("  profile: {PROFILE}");

    if !has_flag(args, "--sacrifice-wifi") {
        println!("\nrefusing to run: this route drops the station link for the link's lifetime.");
        println!("re-run with --sacrifice-wifi when losing Wi-Fi here is acceptable.");
        bail!("--sacrifice-wifi missing");
    }

    let secret = random_secret()?;
    let ssid = flag_value(args, "--ssid").unwrap_or_else(|| {
        // Spike-local name; the spec treats the SSID as opaque bytes in LINK_OFFER.
        format!("Qurb-S2-{}", &secret[..6])
    });

    let mut guard = LinkGuard::new(station.connection.clone());
    println!("\n== bring-up");
    let started = Instant::now();
    let out = run(
        "nmcli",
        &[
            "device",
            "wifi",
            "hotspot",
            "ifname",
            IFACE,
            "con-name",
            PROFILE,
            "ssid",
            &ssid,
            "band",
            band,
            "channel",
            &channel.to_string(),
            "password",
            &secret,
        ],
    )?;
    if !out.status.success() {
        bail!(
            "nmcli could not create the hotspot: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    let mut up = false;
    while started.elapsed() < AP_UP_TIMEOUT {
        let station_now = Station::read()?;
        if station_now.iface_type == "ap" {
            up = true;
            break;
        }
        sleep(Duration::from_millis(500));
    }
    let bring_up = started.elapsed();
    if !up {
        bail!(
            "AP did not report type=ap within {AP_UP_TIMEOUT:?}; was on {:?}",
            Station::read().ok().map(|s| s.iface_type)
        );
    }

    let addr = nmcli_field(IFACE, "IP4.ADDRESS[1]").unwrap_or_else(|| "(none)".into());
    let reported_channel = Station::read()?.channel;
    println!(
        "  AP up after {:.1} s on channel {:?}",
        bring_up.as_secs_f32(),
        reported_channel
    );
    println!("  {IFACE} address: {addr}");

    println!("\n== LINK_OFFER (spec §9.2 shape)");
    println!("  kind        = 2 (soft AP)");
    println!("  host        = 1 (sender hosts)");
    println!("  band        = {}", if band == "a" { 2 } else { 1 });
    println!("  channel     = {channel}");
    println!("  ssid        = {ssid:?}");
    println!("  secret      = {secret} ({} chars)", secret.len());
    println!("  addr_hint   = {addr}");
    println!("  port        = 0 (no endpoint in S2; S3 supplies it)");

    if keep {
        guard.disarm();
        println!("\nleaving the link up. Run `s2-link-host teardown` when you are done.");
        return Ok(());
    }

    drop(guard);
    println!("\n  link lived {:.1} s", started.elapsed().as_secs_f32());
    Ok(())
}

fn cmd_teardown() -> Result<()> {
    println!("== teardown");
    run_quiet("nmcli", &["con", "down", PROFILE]);
    run_quiet("nmcli", &["con", "delete", PROFILE]);
    let station = Station::read()?;
    if station.iface_type != "managed" || !station.up {
        run_quiet("nmcli", &["device", "connect", IFACE]);
    }
    let started = Instant::now();
    loop {
        let station = Station::read()?;
        if station.up && station.iface_type == "managed" {
            println!(
                "  station back on channel {:?} after {:.1} s",
                station.channel,
                started.elapsed().as_secs_f32()
            );
            return Ok(());
        }
        if started.elapsed() > STATION_BACK_TIMEOUT {
            bail!("station did not come back within {STATION_BACK_TIMEOUT:?}");
        }
        sleep(Duration::from_millis(500));
    }
}

// ---------------------------------------------------------------- guard

fn cmd_guard(args: &[String]) -> Result<()> {
    let target = flag_value(args, "--target").unwrap_or_else(|| {
        Station::read()
            .ok()
            .and_then(|s| s.gateway)
            .unwrap_or_else(|| "1.1.1.1".to_string())
    });
    let seconds: u64 = match flag_value(args, "--seconds") {
        Some(raw) => raw
            .parse()
            .with_context(|| format!("--seconds {raw:?} is not a number"))?,
        None => 60,
    };
    println!("== guard: ping {target} every 500 ms for {seconds} s");
    let started = Instant::now();
    let mut sent = 0u32;
    let mut lost = 0u32;
    let mut worst_gap = 0.0f64;
    let mut last_ok: Option<Instant> = None;
    while started.elapsed() < Duration::from_secs(seconds) {
        sent += 1;
        let ok = run("ping", &["-c", "1", "-W", "1", &target])
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            if let Some(previous) = last_ok {
                let gap = previous.elapsed().as_secs_f64();
                if gap > worst_gap {
                    worst_gap = gap;
                }
                if gap > 2.0 {
                    println!(
                        "  gap of {gap:.1} s at t={:.1} s",
                        started.elapsed().as_secs_f64()
                    );
                }
            }
            last_ok = Some(Instant::now());
        } else {
            lost += 1;
        }
    }
    println!("  {sent} sent, {lost} failed, worst gap between successes {worst_gap:.1} s");
    Ok(())
}
