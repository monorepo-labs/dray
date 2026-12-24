use rune::{El, Icon, Side, icon, row};
use ui_theme::Theme;

use crate::{dray, lucide};

/// What a server runs on, as its `kind` says on the wire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ServerKind {
    Mac,
    Linux,
    Windows,
    Boat,
    Cloud,
    /// Never said.
    #[default]
    Server,
}

impl ServerKind {
    /// `ServerInfo.kind`. One this build has never heard of is a plain server.
    pub fn from_wire(kind: &str) -> Self {
        match kind {
            "mac" => Self::Mac,
            "linux" => Self::Linux,
            "windows" => Self::Windows,
            "boat" => Self::Boat,
            "cloud" => Self::Cloud,
            _ => Self::Server,
        }
    }
}

/// A server's type icon: its kind's, or the rack for one never seen (`ServerIcons.tsx`).
pub fn kind_glyph(kind: Option<ServerKind>) -> &'static Icon {
    match kind.unwrap_or_default() {
        ServerKind::Mac => &dray::MAC,
        ServerKind::Linux => &dray::LINUX,
        ServerKind::Windows => &dray::WINDOWS,
        ServerKind::Boat => &dray::BOAT,
        ServerKind::Cloud => &dray::CLOUD,
        ServerKind::Server => &dray::SERVERS,
    }
}

/// A server the app knows, as far as its icon goes.
#[derive(Clone, Copy, Debug)]
pub struct Machine<'a> {
    /// What the server is known by.
    pub id: &'a str,
    pub name: &'a str,
    /// This Mac.
    pub local: bool,
    pub kind: Option<ServerKind>,
}

/// A machine as the vault draws it: the laptop for this one, the boat for a
/// sandbox, the rack for any other server (`MachineIcon.tsx`).
pub fn machine_glyph(local: bool, kind: Option<ServerKind>) -> &'static Icon {
    match kind {
        _ if local => &dray::LAPTOP,
        Some(ServerKind::Boat) => &dray::BOAT,
        _ => &dray::SERVERS,
    }
}

/// [`machine_glyph`] for a machine known by what a closed card recorded: its
/// name, or its id where it had none.
pub fn machine_named<'a>(name: &str, servers: &[Machine<'a>]) -> &'static Icon {
    let found = |same: fn(&Machine<'a>) -> &'a str| servers.iter().find(|m| same(m) == name);
    match found(|m| m.name) {
        Some(m) => machine_glyph(m.local, m.kind),
        None if matches!(name, "Mac" | "this machine" | "local") => &dray::LAPTOP,
        None => found(|m| m.id).map_or(&dray::SERVERS, |m| machine_glyph(m.local, m.kind)),
    }
}

/// A server glyph saying a task runs on another machine, its name in the
/// tooltip. The glyph alone, since a task row is already full. `None` for no name;
/// the caller leaves This Mac's own out too (`MachineMark.tsx`).
pub fn machine_mark(look: &Theme, machine: &str) -> Option<El> {
    if machine.is_empty() {
        return None;
    }
    let says = format!("Runs on {machine}");
    Some(
        row()
            .shrink_by(0.0)
            .role("img")
            .label(says.clone())
            .help(says)
            .help_side(Side::Bottom)
            .child(icon(&lucide::SERVER, 12.0).color(look.c.muted_foreground)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(got: &Icon, want: &Icon) {
        assert_eq!(got.name, want.name);
    }

    #[test]
    fn a_machine_is_a_laptop_a_boat_or_a_rack() {
        is(machine_glyph(true, Some(ServerKind::Linux)), &dray::LAPTOP);
        is(machine_glyph(false, Some(ServerKind::Boat)), &dray::BOAT);
        is(machine_glyph(false, Some(ServerKind::Mac)), &dray::SERVERS);
        is(machine_glyph(false, None), &dray::SERVERS);
    }

    #[test]
    fn a_recorded_name_finds_its_server_first() {
        let servers = [
            Machine {
                id: "boat-1",
                name: "Mac",
                local: false,
                kind: Some(ServerKind::Boat),
            },
            Machine {
                id: "local",
                name: "studio",
                local: true,
                kind: Some(ServerKind::Mac),
            },
        ];
        is(machine_named("Mac", &servers), &dray::BOAT);
        is(machine_named("studio", &servers), &dray::LAPTOP);
        is(machine_named("Mac", &[]), &dray::LAPTOP);
        is(machine_named("this machine", &[]), &dray::LAPTOP);
        is(machine_named("gone", &servers), &dray::SERVERS);
        is(machine_named("boat-1", &servers), &dray::BOAT);
    }

    #[test]
    fn an_unknown_kind_is_a_rack() {
        is(kind_glyph(Some(ServerKind::from_wire("mainframe"))), &dray::SERVERS);
        is(kind_glyph(Some(ServerKind::from_wire("cloud"))), &dray::CLOUD);
        is(kind_glyph(None), &dray::SERVERS);
    }
}
