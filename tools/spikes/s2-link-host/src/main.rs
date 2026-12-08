//! Spike S2 — host a direct link from Linux without losing the station link.
//!
//! The question this answers is ADR-0003's: can a Linux host keep a station link up while a
//! second link (soft AP or P2P group) serves the phone, and if so on which channel and with
//! which radio.
//!
//! Two halves, one of which is harmless:
//!
//! * `inspect` reads the radio, NetworkManager and polkit state per adapter and prints a
//!   verdict. It changes nothing and never touches the radio.
//! * `host` actually brings a link up. It refuses to run without `--sacrifice-wifi`, because
//!   on a single-radio host the link takes that radio over and its station link drops until
//!   teardown.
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

/// Interface used when the caller does not name one.
const DEFAULT_IFACE: &str = "wlan0";
/// NetworkManager connection profile the spike creates and removes.
const PROFILE: &str = "qurb-s2";
/// How long `host` waits for the AP to report itself up.
const AP_UP_TIMEOUT: Duration = Duration::from_secs(25);
/// How long teardown waits for a station link to come back.
const STATION_BACK_TIMEOUT: Duration = Duration::from_secs(30);

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("inspect") => cmd_inspect(&args[1..]),
        Some("plan") => cmd_plan(&args[1..]),
        Some("host") => cmd_host(&args[1..]),
        Some("teardown") => cmd_teardown(&args[1..]),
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

  inspect [--iface <name>] [--probe-privileges]
                                 read radio, NM and polkit state; changes nothing
  plan [--iface <name>]          print the exact commands the route would run
  host --sacrifice-wifi          take the interface over and serve a soft AP
       [--iface <name>]          default {DEFAULT_IFACE}
       [--channel <n>]           default: the station's channel
       [--keep]                  leave the link up instead of tearing it down
       [--ssid <name>]
  teardown [--iface <name>]      remove the profile and restore the station link
  guard [--iface <name>] [--target <ipv4>] [--seconds N]
                                 ping continuously, report gaps (station still up?)

Nothing here needs root. A second, AP-capable radio makes the link free; a single radio
means hosting costs its station link."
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

fn iface_arg(args: &[String]) -> String {
    flag_value(args, "--iface").unwrap_or_else(|| DEFAULT_IFACE.to_string())
}

// ---------------------------------------------------------------- adapter discovery

/// Wireless interfaces on this host: names with a `phy80211` symlink.
fn wifi_ifaces() -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir("/sys/class/net")
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let is_wifi = fs::metadata(format!("/sys/class/net/{name}/phy80211")).is_ok();
                    (is_wifi && name.starts_with("wl")).then_some(name)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The phy name (`phy0`, `phy1`) an interface belongs to.
fn phy_of(iface: &str) -> Option<String> {
    let link = fs::read_link(format!("/sys/class/net/{iface}/phy80211")).ok()?;
    Some(link.file_name()?.to_string_lossy().into_owned())
}

/// Driver name from sysfs, e.g. `iwlwifi`, `rtl8xxxu`.
fn driver_of(iface: &str) -> String {
    fs::read_link(format!("/sys/class/net/{iface}/device/driver"))
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "(unknown)".to_string())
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

/// Everything `inspect` needs from one phy.
struct Phy {
    channels: Vec<Channel>,
    combos: Vec<Combo>,
    modes: Vec<String>,
}

impl Phy {
    fn read(name: &str) -> Result<Self> {
        let text = run_text("iw", &["phy", name, "info"])?;
        Ok(Self {
            channels: parse_channels(&text),
            combos: parse_combos(&text),
            modes: parse_modes(&text),
        })
    }

    fn channel(&self, num: u16) -> Option<&Channel> {
        self.channels.iter().find(|c| c.num == num)
    }

    fn supports_ap(&self) -> bool {
        self.modes.iter().any(|m| m == "AP")
    }

    fn supports_p2p_go(&self) -> bool {
        self.modes.iter().any(|m| m == "P2P-GO")
    }

    /// Channels the phy may initiate a network on, in the given band.
    fn ir_channels(&self, band: u8) -> Vec<&Channel> {
        self.channels
            .iter()
            .filter(|c| c.band == band && !c.disabled && !c.no_ir)
            .collect()
    }

    fn bands(&self) -> Vec<u8> {
        let mut bands: Vec<u8> = self.channels.iter().map(|c| c.band).collect();
        bands.sort_unstable();
        bands.dedup();
        bands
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
            // Anything else (`HT Capability overrides:`, a bitrate line) starts a new section,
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

// ---------------------------------------------------------------- station

/// The state of one interface right now.
#[derive(Debug, Clone)]
struct Station {
    iface_type: String,
    channel: Option<u16>,
    ssid: String,
    gateway: Option<String>,
    connection: Option<String>,
    up: bool,
}

impl Station {
    fn read(iface: &str) -> Result<Self> {
        let info = run_text("iw", &["dev", iface, "info"]).unwrap_or_default();
        let link = run_text("iw", &["dev", iface, "link"]).unwrap_or_default();

        let iface_type = info
            .lines()
            .find_map(|l| l.trim().strip_prefix("type "))
            .unwrap_or("unknown")
            .to_string();

        let mut channel = None;
        for line in info.lines() {
            if let Some(rest) = line.trim().strip_prefix("channel ") {
                channel = rest
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<u16>().ok());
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
                    .find(|l| l.contains(iface))
                    .and_then(|l| l.split_whitespace().nth(2).map(str::to_string))
            });

        let connection = nmcli_field(iface, "GENERAL.CONNECTION");

        Ok(Self {
            iface_type,
            channel,
            ssid,
            gateway,
            connection,
            up,
        })
    }

    /// `iw` prints the mode as `AP`/`managed`, so compare without case.
    fn is_ap(&self) -> bool {
        self.iface_type.eq_ignore_ascii_case("ap")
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
    let explicit = flag_value(args, "--iface");
    let ifaces = match &explicit {
        Some(name) => vec![name.clone()],
        None => wifi_ifaces(),
    };
    if ifaces.is_empty() {
        bail!("no wireless interfaces found under /sys/class/net");
    }

    let nm_version = run_text("nmcli", &["--version"]).unwrap_or_else(|_| "missing".into());
    let share_protected =
        polkit_allow_active("org.freedesktop.NetworkManager.wifi.share.protected");
    let dnsmasq_present = Command::new("dnsmasq").arg("--version").output().is_ok();

    println!("== host");
    println!("  NetworkManager: {}", nm_version.trim());
    println!(
        "  polkit wifi.share.protected allow_active: {}",
        share_protected.as_deref().unwrap_or("(not found)")
    );
    println!("  dnsmasq present: {dnsmasq_present} (NetworkManager serves DHCP with it)");

    for iface in &ifaces {
        let Some(phy_name) = phy_of(iface) else {
            println!("\n== {iface}: no phy80211 (not a wireless interface?)");
            continue;
        };
        let phy = Phy::read(&phy_name)?;
        let station = Station::read(iface)?;
        let ap_capable =
            nmcli_field(iface, "WIFI-PROPERTIES.AP").unwrap_or_else(|| "unknown".into());
        let band_2 = nmcli_field(iface, "WIFI-PROPERTIES.2GHZ").unwrap_or_else(|| "?".into());
        let band_5 = nmcli_field(iface, "WIFI-PROPERTIES.5GHZ").unwrap_or_else(|| "?".into());

        println!("\n== {iface} ({phy_name}, driver {})", driver_of(iface));
        println!(
            "  state: type={} up={} channel={:?} ssid={:?} connection={:?}",
            station.iface_type, station.up, station.channel, station.ssid, station.connection
        );
        println!(
            "  gateway on this iface: {}",
            station.gateway.as_deref().unwrap_or("(none)")
        );
        println!("  driver modes: {}", phy.modes.join(", "));
        println!("  NM: AP={ap_capable} 2.4GHz={band_2} 5GHz={band_5}");

        for (i, combo) in phy.combos.iter().enumerate() {
            println!(
                "  combination [{}]: managed={} ap={} p2p-go={} channels<={}",
                i + 1,
                combo.has_managed,
                combo.has_ap,
                combo.has_p2p_go,
                combo.channels
            );
        }

        let ir24 = phy.ir_channels(1);
        let ir5 = phy.ir_channels(2);
        println!("  IR channels 2.4 GHz: {}", describe(&ir24));
        println!("  IR channels 5 GHz:   {}", describe(&ir5));

        verdict(&phy, &station, &ap_capable);
    }

    if has_flag(args, "--probe-privileges") {
        let phy_name = flag_value(args, "--iface")
            .and_then(|name| phy_of(&name))
            .or_else(|| phy_of(DEFAULT_IFACE))
            .context("no interface to probe")?;
        println!("\n== privilege probe (creates and removes an extra AP interface on {phy_name})");
        match run(
            "iw",
            &[
                "phy",
                &phy_name,
                "interface",
                "add",
                "qurb-probe",
                "type",
                "__ap",
            ],
        ) {
            Ok(out) if out.status.success() => {
                println!("  created qurb-probe without privileges");
                run_quiet("iw", &["dev", "qurb-probe", "del"]);
                println!("  removed it again");
            }
            Ok(out) => println!("  refused: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Err(err) => println!("  could not run iw: {err}"),
        }
    }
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

fn verdict(phy: &Phy, station: &Station, ap_capable: &str) {
    let bands: Vec<String> = phy.bands().iter().map(u8::to_string).collect();
    let hostable = phy.supports_ap() && ap_capable == "yes";

    if !hostable {
        println!(
            "  => cannot host a link: driver modes {} and NM AP={ap_capable} exclude AP{}",
            phy.modes.join("/"),
            if phy.supports_p2p_go() {
                ""
            } else {
                " and P2P-GO"
            }
        );
        return;
    }

    println!("  => can host an AP (bands {})", bands.join(", "));
    match phy.managed_plus_ap() {
        Some(combo) => {
            let shared = combo.channels == 1;
            println!(
                "     a station on this same phy would need #channels <= {} — the AP must share \
                 the station's channel",
                combo.channels
            );
            if shared {
                if let Some(ch) = station.channel {
                    println!(
                        "     (this phy is currently a station on {ch}, so an AP here would \
                              take that link down)"
                    );
                }
            }
        }
        None => println!("     no combination runs a station and an AP together on this phy"),
    }
    if let Some(p2p) = phy.managed_plus_p2p() {
        println!(
            "     station + P2P-GO is allowed with #channels <= {} — a group may leave the station's channel",
            p2p.channels
        );
    }
}

// ---------------------------------------------------------------- plan

fn cmd_plan(args: &[String]) -> Result<()> {
    let iface = iface_arg(args);
    let station = Station::read(&iface)?;
    let phy_name = phy_of(&iface).unwrap_or_else(|| "(unknown)".to_string());
    let channel = station.channel.unwrap_or(0);
    let band = if (36..=177).contains(&channel) {
        "a"
    } else {
        "bg"
    };

    println!("Interface {iface} ({phy_name}), station channel {channel} -> band {band}.\n");
    println!("route nm-hotspot — no privileges:");
    println!("  nmcli device wifi hotspot ifname {iface} con-name {PROFILE} \\");
    println!("        ssid <ssid> band {band} channel {channel} password <43-char secret>");
    println!("  # NetworkManager runs dnsmasq for DHCP; the address is read back from NM,");
    println!("  # never assumed.");
    println!("  nmcli con down {PROFILE} && nmcli con delete {PROFILE}");
    println!("  nmcli con up <previous connection>   # only if this iface was a station\n");
    println!("If this iface is the host's own uplink, hosting costs that uplink. A second,");
    println!(
        "AP-capable radio avoids the cost entirely: host on it, keep the uplink where it is.\n"
    );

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

/// Removes the profile and restores the interface's previous connection, on success and on
/// failure alike.
///
/// `Drop` runs for every early return; a `SIGKILL`ed process skips it, which is what the
/// `teardown` subcommand is for (ADR-0003 exit criterion 4).
struct LinkGuard {
    iface: String,
    previous: Option<String>,
    armed: bool,
}

impl LinkGuard {
    fn new(iface: &str, previous: Option<String>) -> Self {
        Self {
            iface: iface.to_string(),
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
        match restore_station(&self.iface, self.previous.as_deref()) {
            Ok(connection) => println!("  {} back on {connection:?}", self.iface),
            Err(err) => eprintln!("  {err}"),
        }
    }
}

/// Puts `iface` back on the connection it had before the spike.
///
/// NetworkManager autoconnects the moment the AP goes down, and on this host it picked a
/// *different* saved network than the one in use before. So an explicit `con up` is issued for
/// the previous profile and the result is verified rather than assumed.
fn restore_station(iface: &str, previous: Option<&str>) -> Result<String> {
    wait_for_managed(iface)?;
    let Some(previous) = previous else {
        run_quiet("nmcli", &["device", "connect", iface]);
        return current_connection(iface);
    };

    let already = nmcli_field(iface, "GENERAL.CONNECTION");
    if already.as_deref() != Some(previous) {
        if already.is_some() {
            run_quiet("nmcli", &["device", "disconnect", iface]);
            wait_for_managed(iface)?;
        }
        run_quiet("nmcli", &["con", "up", previous, "ifname", iface]);
    }

    let started = Instant::now();
    loop {
        let now = nmcli_field(iface, "GENERAL.CONNECTION");
        if now.as_deref() == Some(previous) && Station::read(iface).map(|s| s.up).unwrap_or(false) {
            return current_connection(iface);
        }
        if started.elapsed() > STATION_BACK_TIMEOUT {
            let actual = nmcli_field(iface, "GENERAL.CONNECTION").unwrap_or_default();
            bail!("{iface} did not return to {previous:?} (now {actual:?})");
        }
        sleep(Duration::from_millis(500));
    }
}

fn current_connection(iface: &str) -> Result<String> {
    nmcli_field(iface, "GENERAL.CONNECTION").context("could not read GENERAL.CONNECTION")
}

fn wait_for_managed(iface: &str) -> Result<Option<u16>> {
    let started = Instant::now();
    loop {
        if let Ok(station) = Station::read(iface) {
            if station.iface_type == "managed" {
                return Ok(station.channel);
            }
        }
        if started.elapsed() > STATION_BACK_TIMEOUT {
            bail!("{iface} did not return to managed within {STATION_BACK_TIMEOUT:?}");
        }
        sleep(Duration::from_millis(500));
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
    let iface = iface_arg(args);
    let keep = has_flag(args, "--keep");
    let station = Station::read(&iface)?;
    let phy_name = phy_of(&iface).context("interface has no phy80211")?;
    let phy = Phy::read(&phy_name)?;
    let ap_capable = nmcli_field(&iface, "WIFI-PROPERTIES.AP").unwrap_or_else(|| "unknown".into());

    if !phy.supports_ap() || ap_capable != "yes" {
        bail!(
            "{iface} cannot host an AP: driver modes [{}], NM AP={ap_capable}",
            phy.modes.join(", ")
        );
    }

    let channel = match flag_value(args, "--channel") {
        Some(raw) => raw
            .parse::<u16>()
            .with_context(|| format!("--channel {raw:?} is not a number"))?,
        None => match station.channel {
            Some(ch) => ch,
            None => {
                let ir5 = phy.ir_channels(2);
                let ir24 = phy.ir_channels(1);
                let pick = ir5
                    .first()
                    .or_else(|| ir24.first())
                    .map(|c| c.num)
                    .context("no IR channel available on this phy")?;
                println!("  ({iface} has no station channel; picking IR channel {pick})");
                pick
            }
        },
    };
    let band = if (36..=177).contains(&channel) {
        "a"
    } else {
        "bg"
    };
    let channel_state = phy.channel(channel);
    match channel_state {
        Some(c) if c.disabled || c.no_ir => bail!(
            "channel {channel} cannot initiate a network on {phy_name} (disabled={}, no_ir={})",
            c.disabled,
            c.no_ir
        ),
        None => bail!("channel {channel} is not listed for {phy_name}"),
        Some(_) => {}
    }

    println!("== plan");
    println!(
        "  host iface: {iface} ({phy_name}, driver {})",
        driver_of(&iface)
    );
    println!(
        "  current state: type={} channel={:?} ssid={:?} connection={:?}",
        station.iface_type, station.channel, station.ssid, station.connection
    );
    println!("  target channel: {channel} (band {band})");
    println!("  profile: {PROFILE}");
    if station.up {
        println!("  cost: this iface is a station now, so its link drops until teardown");
    } else {
        println!("  cost: none — this iface is idle, the host's uplink is untouched");
    }

    if !has_flag(args, "--sacrifice-wifi") {
        println!("\nrefusing to run without --sacrifice-wifi (it is the acknowledgement that this");
        println!("interface may lose its station link).");
        bail!("--sacrifice-wifi missing");
    }

    let secret = random_secret()?;
    let ssid = flag_value(args, "--ssid").unwrap_or_else(|| {
        // Spike-local name; the spec carries LINK_OFFER.ssid as opaque bytes.
        format!("Qurb-S2-{}", &secret[..6])
    });

    let mut guard = LinkGuard::new(&iface, station.connection.clone());
    println!("\n== bring-up");
    let started = Instant::now();

    // NetworkManager will not activate an AP profile over a live station link: the supplicant
    // is still attached to the old BSS and activation fails with "802.1X supplicant took too
    // long to authenticate" (measured on this host). Disconnect first, then build the profile.
    if station.up {
        println!("  disconnecting the station link on {iface} first");
        run_quiet("nmcli", &["device", "disconnect", &iface]);
        let waited = Instant::now();
        loop {
            let still_up = Station::read(&iface).map(|s| s.up).unwrap_or(false);
            if !still_up {
                break;
            }
            if waited.elapsed() > Duration::from_secs(15) {
                bail!("{iface} did not disconnect within 15 s");
            }
            sleep(Duration::from_millis(300));
        }
    }
    run_quiet("nmcli", &["con", "delete", PROFILE]);
    let added = run(
        "nmcli",
        &[
            "con",
            "add",
            "type",
            "wifi",
            "ifname",
            &iface,
            "con-name",
            PROFILE,
            "ssid",
            &ssid,
            "802-11-wireless.mode",
            "ap",
            "802-11-wireless.band",
            band,
            "802-11-wireless.channel",
            &channel.to_string(),
            "wifi-sec.key-mgmt",
            "wpa-psk",
            "wifi-sec.psk",
            &secret,
            "ipv4.method",
            "shared",
        ],
    )?;
    if !added.status.success() {
        bail!(
            "nmcli con add failed: {}",
            String::from_utf8_lossy(&added.stderr).trim()
        );
    }
    let activated = run("nmcli", &["con", "up", PROFILE])?;
    if !activated.status.success() {
        bail!(
            "nmcli con up failed: {}",
            String::from_utf8_lossy(&activated.stderr).trim()
        );
    }

    let mut up = false;
    while started.elapsed() < AP_UP_TIMEOUT {
        if Station::read(&iface).map(|s| s.is_ap()).unwrap_or(false) {
            up = true;
            break;
        }
        sleep(Duration::from_millis(500));
    }
    let bring_up = started.elapsed();
    if !up {
        bail!(
            "AP did not report type=ap within {AP_UP_TIMEOUT:?} (state now {:?})",
            Station::read(&iface).map(|s| s.iface_type)
        );
    }

    // `IP4.ADDRESS` is indexed (`IP4.ADDRESS[1]:10.42.0.1/24`); ask for the property and take
    // the first index rather than querying `IP4.ADDRESS[1]`, which nmcli does not resolve.
    let addr = nmcli_field(&iface, "IP4.ADDRESS")
        .map(|value| value.split(',').next().unwrap_or(&value).to_string())
        .unwrap_or_else(|| "(none)".into());
    let reported = Station::read(&iface)?;
    println!(
        "  AP up after {:.1} s on channel {:?}",
        bring_up.as_secs_f32(),
        reported.channel
    );
    println!("  {iface} address: {addr}");

    println!("\n== LINK_OFFER (spec §9.2 shape)");
    println!("  kind        = 2 (soft AP)");
    println!("  host        = 1 (sender hosts)");
    println!("  band        = {}", if band == "a" { 2 } else { 1 });
    println!("  channel     = {}", reported.channel.unwrap_or(channel));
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

fn cmd_teardown(args: &[String]) -> Result<()> {
    let iface = iface_arg(args);
    println!("== teardown ({iface})");
    run_quiet("nmcli", &["con", "down", PROFILE]);
    run_quiet("nmcli", &["con", "delete", PROFILE]);
    if Station::read(&iface)?.is_ap() {
        run_quiet("nmcli", &["device", "disconnect", &iface]);
    }

    // A killed `host` leaves no record of the connection that was in use, so the caller can
    // name it; otherwise NetworkManager's autoconnect chooses and we report what it chose.
    if let Some(previous) = flag_value(args, "--restore") {
        let restored = restore_station(&iface, Some(previous.as_str()))?;
        println!("  {iface} back on {restored:?}");
        return Ok(());
    }

    let channel = wait_for_managed(&iface)?;
    let started = Instant::now();
    while Station::read(&iface).map(|s| !s.up).unwrap_or(true) {
        if started.elapsed() > STATION_BACK_TIMEOUT {
            bail!("{iface} is managed but not connected after teardown");
        }
        sleep(Duration::from_millis(500));
    }
    println!(
        "  {iface} connected to {:?} on channel {channel:?}",
        nmcli_field(&iface, "GENERAL.CONNECTION").unwrap_or_default()
    );
    Ok(())
}

// ---------------------------------------------------------------- guard

/// IPv4 address of an interface, so a guard ping can bind a source address rather than only an
/// interface name. Binding the address keeps replies symmetric when two interfaces sit on the
/// same L2 network, which is exactly this host's situation.
fn ipv4_of(iface: &str) -> Option<String> {
    let text = run_text("ip", &["-4", "-o", "addr", "show", "dev", iface]).ok()?;
    let inet = text.split(" inet ").nth(1)?;
    Some(inet.split('/').next()?.to_string())
}

fn cmd_guard(args: &[String]) -> Result<()> {
    let iface = flag_value(args, "--iface");
    let target = flag_value(args, "--target").unwrap_or_else(|| "192.168.1.1".to_string());
    let source = iface.as_deref().and_then(ipv4_of);
    let seconds: u64 = match flag_value(args, "--seconds") {
        Some(raw) => raw
            .parse()
            .with_context(|| format!("--seconds {raw:?} is not a number"))?,
        None => 60,
    };
    println!(
        "== guard: ping {target} via {} (source {}) every 500 ms for {seconds} s",
        iface.as_deref().unwrap_or("(default route)"),
        source.as_deref().unwrap_or("route"),
    );
    let started = Instant::now();
    let mut sent = 0u32;
    let mut lost = 0u32;
    let mut worst_gap = 0.0f64;
    let mut last_ok: Option<Instant> = None;
    while started.elapsed() < Duration::from_secs(seconds) {
        sent += 1;
        let mut command = Command::new("ping");
        match (&source, &iface) {
            (Some(address), _) => {
                command.args(["-I", address]);
            }
            (None, Some(iface)) => {
                command.args(["-I", iface]);
            }
            (None, None) => {}
        }
        let ok = command
            .args(["-c", "1", "-W", "1", &target])
            .output()
            .map(|out| out.status.success())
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
    if let Some(iface) = &iface {
        let link = run_text("iw", &["dev", iface, "link"]).unwrap_or_default();
        let state = nmcli_field(iface, "GENERAL.STATE").unwrap_or_default();
        println!(
            "  link state at end: nmcli={state}, iw={}",
            link.lines()
                .find(|l| l.contains("Connected to") || l.contains("Not connected"))
                .unwrap_or("(unknown)")
                .trim()
        );
    }
    Ok(())
}
