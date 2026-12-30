// The game's own density functions, printed so they can be put beside ours.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied, and it is never committed with that jar.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" DensityParity <world seed> <names file>
//
// One line per name: the name, then the function's value at four fixed points, in the same order the Rust
// side prints them.

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import net.minecraft.core.Holder;
import net.minecraft.core.HolderGetter;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunction;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

public final class DensityParity {
    /// The same four points the Rust side evaluates.
    private static final int[][] POINTS = {{0, 64, 0}, {0, 0, 0}, {16, 100, -32}, {-100, 40, 250}};

    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        long seed = Long.parseLong(args[0]);
        List<String> names = Files.readAllLines(Path.of(args[1]));
        HolderLookup.Provider provider = VanillaRegistries.createWorldLookup();
        HolderGetter<NormalNoise> noises = provider.lookupOrThrow(Registries.NOISE);
        Holder<NoiseGeneratorSettings> settings =
            provider.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        RandomState state = RandomState.createForTesting(noises, seed, settings.value());
        HolderGetter<DensityFunction> functions = provider.lookupOrThrow(Registries.DENSITY_FUNCTION);
        for (String name : names) {
            if (name.isBlank()) {
                continue;
            }
            StringBuilder line = new StringBuilder(name);
            try {
                DensityFunction function = functions
                    .getOrThrow(ResourceKey.create(Registries.DENSITY_FUNCTION, Identifier.parse(name)))
                    .value();
                for (int[] point : POINTS) {
                    line.append(" ").append(state.sampleBlockValueUncached(function, point[0], point[1], point[2]));
                }
            } catch (Throwable failure) {
                line.append(" error ").append(failure.getClass().getSimpleName());
            }
            System.out.println(line);
        }
    }
}
