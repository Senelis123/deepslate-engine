//! Who is running the command.
//!
//! A command tree is the same for everyone; what differs is which nodes a source may use and where the
//! relative coordinates point. The game asks a source three things while parsing and executing: its
//! permission level, its position and its rotation. Everything else - inventory, world, entity - belongs to
//! the server and arrives at execution, so this crate keeps only the part parsing depends on.

/// The source a command line is parsed for.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandSource {
    /// The source's name, for messages.
    pub name: String,
    /// The permission level, 0 to 4. The game's four named levels map onto 2, 3 and 4.
    pub permission_level: u8,
    /// Where the source is, which is what `~` is relative to.
    pub position: [f64; 3],
    /// Which way the source looks, in degrees.
    pub rotation: [f32; 2],
}

impl Default for CommandSource {
    fn default() -> Self {
        Self {
            name: String::new(),
            permission_level: 0,
            position: [0.0; 3],
            rotation: [0.0; 2],
        }
    }
}

impl CommandSource {
    /// A source at `permission_level`.
    #[must_use]
    pub fn with_permission(permission_level: u8) -> Self {
        Self {
            permission_level,
            ..Self::default()
        }
    }

    /// The server console: level 4, at the origin.
    #[must_use]
    pub fn console() -> Self {
        Self {
            name: "Server".to_owned(),
            permission_level: 4,
            ..Self::default()
        }
    }

    /// Whether this source may use a node that needs `permission`.
    #[must_use]
    pub fn allows(&self, permission: crate::node::Permission) -> bool {
        self.permission_level >= permission.level()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::Permission;

    #[test]
    fn the_named_levels_map_onto_the_numeric_ones() {
        assert_eq!(Permission::Always.level(), 0);
        assert_eq!(Permission::Gamemasters.level(), 2);
        assert_eq!(Permission::Admins.level(), 3);
        assert_eq!(Permission::Owners.level(), 4);
    }

    #[test]
    fn a_level_zero_source_may_not_use_a_gamemaster_node() {
        let player = CommandSource::with_permission(0);
        assert!(player.allows(Permission::Always));
        assert!(!player.allows(Permission::Gamemasters));
        assert!(CommandSource::console().allows(Permission::Owners));
    }
}
