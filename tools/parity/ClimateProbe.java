package net.minecraft.world.level.levelgen;

import java.util.List;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;

//! The game's own six climate numbers per quart cell, straight out of the 26.4.1 jar.
//!
//! This is the ground truth for every biome question: it prints what the game's `Climate$Sampler` answers, so a
//! disagreement with the generator's own `climate_at` is a fact rather than an inference. It lives in the
//! `net.minecraft.world.level.levelgen` package because `NoiseRouterData.overworld` is protected, and it reads the
//! jar's built-in data through `ServerPacksSource`, so it needs no datapack on disk.
//!
//! Build and run (a JDK 25 is needed; the jar must be unsigned first, because a class in a signed package cannot be
//! mixed with an unsigned one):
//!
//!     python3 - <<'EOF'
//!     import zipfile
//!     src = 'versions/26.4.1/server-26.4.1.jar'
//!     zin = zipfile.ZipFile(src); zout = zipfile.ZipFile('server-unsigned.jar', 'w', zipfile.ZIP_STORED)
//!     for item in zin.infolist():
//!         name = item.filename
//!         if name == 'META-INF/MANIFEST.MF' or (name.startswith('META-INF/') and name.endswith(('.SF', '.RSA', '.DSA'))):
//!             continue
//!         zout.writestr(item, zin.read(item))
//!     zout.close()
//!     EOF
//!     javac -cp "server-unsigned.jar:libraries/*" -d classes tools/parity/ClimateProbe.java
//!     java -cp "classes:server-unsigned.jar:libraries/*" net.minecraft.world.level.levelgen.ClimateProbe <seed> <cx> <cz>
//!
//! One line per quart cell: `CELL cx cz quartX quartY quartZ TargetPoint[temperature=..., ...]`. The numbers are the
//! game's quantized axes, which are what `params.json` and the generator's `climate_at` are compared against.
//!
//! `BiomePick.java` reads the same six numbers on stdin and prints the biome the game's own parameter list picks for
//! them, so the selection can be checked without touching the generator.
public final class ClimateProbe {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.setVersion(net.minecraft.DetectedVersion.BUILT_IN);
        Bootstrap.bootStrap();
        var vanilla = ServerPacksSource.createVanillaPackSource();
        var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
            List.<net.minecraft.server.packs.PackResources>of(vanilla.fullResources()));
        var base = RegistryAccess.fromRegistryOfRegistries(net.minecraft.core.registries.BuiltInRegistries.REGISTRY);
        java.util.List<net.minecraft.core.HolderLookup.RegistryLookup<?>> lookups = new java.util.ArrayList<>();
        base.registries().forEach(entry -> lookups.add((net.minecraft.core.HolderLookup.RegistryLookup<?>) entry.value()));
        java.util.List<RegistryDataLoader.RegistryData<?>> wanted = new java.util.ArrayList<>();
        for (var data : RegistryDataLoader.WORLD_REGISTRIES) {
            String key = data.key().toString();
            if (key.contains("worldgen/noise]") || key.contains("density_function")) wanted.add(data);
        }
        RegistryAccess.Frozen access = RegistryDataLoader
            .load(resources, lookups, wanted, Runnable::run).join();
        var noises = access.lookupOrThrow(Registries.NOISE);
        var functions = access.lookupOrThrow(Registries.DENSITY_FUNCTION);
        long seed = Long.parseLong(args.length > 0 ? args[0] : "-1125427926");
        NoiseRouter router = NoiseRouterData.overworld(functions, NoiseRouterData.OVERWORLD_FUNCTIONS);
        RandomState state = new RandomState(noises, seed, false, router,
            new VerticalAnchor.Context(-64, 384, 63));
        Climate.Sampler sampler = state.createClimateSampler(SamplerContext.EMPTY_UNCACHED);
        int cx = Integer.parseInt(args.length > 1 ? args[1] : "0");
        int cz = Integer.parseInt(args.length > 2 ? args[2] : "0");
        for (int qy = -16; qy <= 79; qy++) {
            for (int qz = 0; qz < 4; qz++) {
                for (int qx = 0; qx < 4; qx++) {
                    Climate.TargetPoint point = sampler.sample(cx * 4 + qx, qy, cz * 4 + qz);
                    System.out.println("CELL " + cx + " " + cz + " " + qx + " " + qy + " " + qz + " " + point);
                }
            }
        }
    }
}
