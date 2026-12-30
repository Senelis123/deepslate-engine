// The game's own overworld biome parameter list, dumped so it can be put beside ours.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied, and the dump it writes is game data, so it is written
// outside the repository and never committed.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" BiomeParameters <output json>
//
// The list is not in the data pack: the overworld's multi noise file is a reference to a preset, and the preset
// is built in code. That is why it has to be dumped rather than read.

import java.io.PrintWriter;
import java.util.List;

import com.mojang.datafixers.util.Pair;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;

public final class BiomeParameters {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        HolderLookup.Provider provider = VanillaRegistries.createWorldLookup();
        Holder<MultiNoiseBiomeSourceParameterList> holder = provider
            .lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
            .getOrThrow(net.minecraft.resources.ResourceKey.create(
                Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST,
                MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD.id()));
        Climate.ParameterList<Holder<Biome>> parameters = holder.value().parameters();
        List<Pair<Climate.ParameterPoint, Holder<Biome>>> values = parameters.values();
        try (PrintWriter out = new PrintWriter(args[0])) {
            out.println("{");
            out.println("  \"count\": " + values.size() + ",");
            out.println("  \"points\": [");
            for (int i = 0; i < values.size(); i++) {
                Climate.ParameterPoint point = values.get(i).getFirst();
                Holder<Biome> biome = values.get(i).getSecond();
                out.println("    {\"biome\": \"" + biome.unwrapKey().orElseThrow().toString().replaceAll(".*/ ", "").replaceAll("\\]", "") + "\",");
                out.println("     \"temperature\": [" + point.temperature().min() + ", " + point.temperature().max() + "],");
                out.println("     \"humidity\": [" + point.humidity().min() + ", " + point.humidity().max() + "],");
                out.println("     \"continentalness\": [" + point.continentalness().min() + ", " + point.continentalness().max() + "],");
                out.println("     \"erosion\": [" + point.erosion().min() + ", " + point.erosion().max() + "],");
                out.println("     \"depth\": [" + point.depth().min() + ", " + point.depth().max() + "],");
                out.println("     \"weirdness\": [" + point.weirdness().min() + ", " + point.weirdness().max() + "],");
                out.println("     \"offset\": " + point.offset() + "}" + (i + 1 < values.size() ? "," : ""));
            }
            out.println("  ]");
            out.println("}");
        }
        System.out.println("dumped " + values.size() + " points to " + args[0]);
    }
}
