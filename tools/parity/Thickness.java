// The game's own cave thickness draws, with the weird thickness bias on.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" Thickness
//
// Six draws in a row from one seeded source, for three seeds. The numbers are in the Rust tests.

import net.minecraft.util.valueproviders.FloatProvider;
import net.minecraft.util.valueproviders.TrapezoidFloat;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.WorldgenRandom;

public final class Thickness {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        // The cave's thickness, with the weird bias, sampled the way the carver samples it.
        FloatProvider thickness = new TrapezoidFloat(0.0f, 3.0f, 1.0f);
        for (long seed : new long[] {1L, 430752881L, -952993783L}) {
            WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(seed));
            StringBuilder line = new StringBuilder("seed " + seed);
            for (int i = 0; i < 6; i++) {
                float value = thickness.sample(random);
                if (random.nextInt(10) == 0) {
                    value *= random.nextFloat() * random.nextFloat() * 3.0f + 1.0f;
                }
                line.append(' ').append(value);
            }
            System.out.println(line);
        }
    }
}
