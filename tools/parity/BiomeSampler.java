// The game's biome at a list of positions, from its own climate sampler and parameter list.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" BiomeSampler <world seed> <positions file>
//
// Each line of the positions file is `x y z` in block coordinates. The six climate axes are sampled uncached at
// the same position the Rust side samples, quantized the way the game quantizes them, and looked up in the
// game's own parameter list.

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import net.minecraft.core.Holder;
import net.minecraft.core.HolderGetter;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunction;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

public final class BiomeSampler {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        long seed = Long.parseLong(args[0]);
        List<String> lines = Files.readAllLines(Path.of(args[1]));
        HolderLookup.Provider provider = VanillaRegistries.createWorldLookup();
        HolderGetter<NormalNoise> noises = provider.lookupOrThrow(Registries.NOISE);
        Holder<NoiseGeneratorSettings> settings =
            provider.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        RandomState state = RandomState.createForTesting(noises, seed, settings.value());
        var router = settings.value().noiseRouter();
        DensityFunction[] axes = {router.temperature(), router.vegetation(), router.continents(),
            router.erosion(), router.depth(), router.ridges()};
        var list = provider.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
            .getOrThrow(ResourceKey.create(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST,
                MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD.id()));
        MultiNoiseBiomeSource source = MultiNoiseBiomeSource.createFromPreset(list);
        for (String line : lines) {
            String[] parts = line.trim().split("\\s+");
            if (parts.length < 3) continue;
            int x = Integer.parseInt(parts[0]);
            int y = Integer.parseInt(parts[1]);
            int z = Integer.parseInt(parts[2]);
            long[] quantized = new long[6];
            for (int i = 0; i < 6; i++) {
                quantized[i] = Climate.quantizeCoord(state.sampleBlockValueUncached(axes[i], x, y, z));
            }
            Climate.TargetPoint target = new Climate.TargetPoint(quantized[0], quantized[1], quantized[2],
                quantized[3], quantized[4], quantized[5]);
            String biome = source.getNoiseBiome(target).unwrapKey().orElseThrow().toString()
                .replaceAll(".*/ ", "").replaceAll("\\]", "");
            System.out.println("biome " + x + " " + y + " " + z + " " + biome);
        }
    }
}
