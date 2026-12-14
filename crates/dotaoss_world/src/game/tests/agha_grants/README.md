Build 6997 observations (`7.42a`), from server Lua:

- `level_one.txt`: no spent skill points.
- `levelled.txt`: native skills learned to the script caps, no talents.
- Each state records `GetLevel()`, `IsHidden()`, and the position among visible abilities (excluding talents and empty placeholders).
- States: initial, Scepter, removed Scepter, reacquired Scepter, Shard + consumed Blessing, Shard alone.
- `upgrades.txt`: changed cooldown, mana, cast range and passive properties of existing abilities, at native skill caps. Cooldowns convert seconds to 30 Hz ticks once; there are no tolerances.

The purchase matrix runs every hero through the validated `LocalMatch` order path. Shop stock advances to its data-defined opening time. Acquiring upgrades never writes ability ranks. Dropping and selling preserve learned grant ranks and running cooldowns; visibility and use still require the upgrade. Parent-ranked companions retain their parent’s rank separately from visibility.
