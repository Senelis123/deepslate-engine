//! Health, armor and the arithmetic of taking a hit.
//!
//! The formulas are the game's own, read out of `CombatRules` in the jar rather than remembered:
//!
//! * `getDamageAfterAbsorb` is `damage * (1 - clamp(armor - damage / (2 + toughness / 4), armor * 0.2, 20) / 25)`,
//!   where the `0.2` is the minimum fraction of armor that always counts and `20` is the most armor that ever
//!   does;
//! * `getDamageAfterMagicAbsorb` is `damage * (1 - clamp(resistance, 0, 20) / 25)`;
//! * `calculateFallDamage` is `floor(fall_power * multiplier)`, where the fall power is the distance fallen
//!   beyond the entity's `safe_fall_distance` attribute (`3.0` for most mobs).
//!
//! Absorption is a separate pool that takes damage before health does, which is the order `actuallyHurt` uses.

/// The most armor points that can ever reduce damage.
pub const MAX_ARMOR: f32 = 20.0;
/// The divisor that turns armor points into a damage fraction.
pub const ARMOR_PROTECTION_DIVIDER: f32 = 25.0;
/// The fraction of armor that protects even against a hit too big for the rest of it.
pub const MIN_ARMOR_RATIO: f32 = 0.2;

/// `CombatRules.getDamageAfterAbsorb`, without the enchantment hook (there are no items yet).
#[must_use]
pub fn after_armor(damage: f32, armor: f32, toughness: f32) -> f32 {
    let divisor = 2.0 + toughness / 4.0;
    let absorbed = (armor - damage / divisor).clamp(armor * MIN_ARMOR_RATIO, MAX_ARMOR);
    damage * (1.0 - absorbed / ARMOR_PROTECTION_DIVIDER)
}

/// `CombatRules.getDamageAfterMagicAbsorb`: resistance levels, capped at 20.
#[must_use]
pub fn after_resistance(damage: f32, resistance: f32) -> f32 {
    damage * (1.0 - resistance.clamp(0.0, 20.0) / ARMOR_PROTECTION_DIVIDER)
}

/// `LivingEntity.calculateFallDamage`: whole points of damage, and nothing at all up to the safe distance.
#[must_use]
pub fn fall_damage(fall_distance: f64, safe_fall_distance: f64, multiplier: f64) -> f32 {
    if fall_distance <= safe_fall_distance {
        return 0.0;
    }
    let power = fall_distance - safe_fall_distance;
    (power * multiplier).floor() as f32
}

/// What a damage source is. The list is short because nothing here has a weapon or a potion yet; the point
/// of the enum is that the caller has to name what hurt the entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageType {
    /// Damage with no cause worth naming: a plugin, a command, the void.
    Generic,
    /// Falling onto something.
    Fall,
    /// Hit by another entity.
    Attack,
    /// Standing in fire or lava.
    Fire,
    /// Out of breath.
    Drowning,
    /// Out of the world.
    Void,
    /// Not hungry enough to live.
    Starvation,
}

impl DamageType {
    /// Whether armor protects against this. Falling, drowning, the void and starvation do not care about it,
    /// which is the same list the game's damage tags encode.
    #[must_use]
    pub const fn bypasses_armor(self) -> bool {
        matches!(
            self,
            Self::Fall | Self::Drowning | Self::Void | Self::Starvation
        )
    }
}

/// A hit: what kind of damage, how much, and how much resistance the entity has to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageSource {
    pub kind: DamageType,
    pub amount: f32,
}

impl DamageSource {
    /// A hit of a named kind.
    #[must_use]
    pub const fn new(kind: DamageType, amount: f32) -> Self {
        Self { kind, amount }
    }
}

/// What a hit did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageOutcome {
    /// Damage that reached health, after armor, resistance and absorption.
    pub applied: f32,
    /// Damage the absorption pool ate.
    pub absorbed: f32,
    /// Whether this hit brought health to zero or below.
    pub died: bool,
}

/// An entity's health and the three pools that stand in front of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Health {
    current: f32,
    max: f32,
    absorption: f32,
    armor: f32,
    toughness: f32,
    resistance: f32,
}

impl Health {
    /// Full health with no armor and no absorption.
    #[must_use]
    pub fn new(max: f32) -> Self {
        Self {
            current: max,
            max,
            absorption: 0.0,
            armor: 0.0,
            toughness: 0.0,
            resistance: 0.0,
        }
    }

    /// Health left.
    #[must_use]
    pub const fn current(&self) -> f32 {
        self.current
    }

    /// The maximum.
    #[must_use]
    pub const fn max(&self) -> f32 {
        self.max
    }

    /// The absorption pool, which takes damage before health does.
    #[must_use]
    pub const fn absorption(&self) -> f32 {
        self.absorption
    }

    /// Armor points, 0 to 20 in vanilla terms.
    #[must_use]
    pub const fn armor(&self) -> f32 {
        self.armor
    }

    /// Armor toughness, which stops a big hit from ignoring armor.
    #[must_use]
    pub const fn toughness(&self) -> f32 {
        self.toughness
    }

    /// Set the armor points and toughness, as equipment would.
    pub fn set_armor(&mut self, armor: f32, toughness: f32) {
        self.armor = armor;
        self.toughness = toughness;
    }

    /// Set the absorption pool, as a golden apple would.
    pub fn set_absorption(&mut self, absorption: f32) {
        self.absorption = absorption.max(0.0);
    }

    /// Set resistance levels, as a potion would.
    pub fn set_resistance(&mut self, resistance: f32) {
        self.resistance = resistance;
    }

    /// Whether health has run out.
    #[must_use]
    pub fn is_dead(&self) -> bool {
        self.current <= 0.0
    }

    /// Add health, never above the maximum.
    pub fn heal(&mut self, amount: f32) {
        self.current = (self.current + amount).min(self.max);
    }

    /// Take a hit, in the game's order: armor, then resistance, then absorption, then health.
    pub fn apply(&mut self, source: DamageSource) -> DamageOutcome {
        if source.amount <= 0.0 || self.is_dead() {
            return DamageOutcome {
                applied: 0.0,
                absorbed: 0.0,
                died: self.is_dead(),
            };
        }
        let mut damage = source.amount;
        if !source.kind.bypasses_armor() {
            damage = after_armor(damage, self.armor, self.toughness);
        }
        damage = after_resistance(damage, self.resistance);

        let absorbed = damage.min(self.absorption);
        self.absorption -= absorbed;
        let remaining = damage - absorbed;
        self.current -= remaining;
        DamageOutcome {
            applied: remaining,
            absorbed,
            died: self.is_dead(),
        }
    }
}
