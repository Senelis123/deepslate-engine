// The game's own carve for one chunk, driven the way the generator drives it.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" CarveStarts <seed> <targetX> <targetZ> <packDir>

import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;

import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.chunk.CarverOutput;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.carver.CanyonWorldCarver;
import net.minecraft.world.level.levelgen.carver.CaveWorldCarver;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.carver.WorldCarver;

public final class CarveStarts {
    private static void single(String[] args) throws Exception {
        long seed = Long.parseLong(args[1]);
        int index = Integer.parseInt(args[2]);
        int sourceX = Integer.parseInt(args[3]);
        int sourceZ = Integer.parseInt(args[4]);
        Path out = Path.of(args[5]);
        Path pack = Path.of(args[6]);
        int targetX = Integer.parseInt(args[7]);
        int targetZ = Integer.parseInt(args[8]);
        CaveWorldCarver cave = load(pack.resolve("carver/cave.json"));
        CaveWorldCarver extra = load(pack.resolve("carver/cave_extra_underground.json"));
        CaveWorldCarver carver = index == 0 ? cave : extra;
        Set<String> blocks = new LinkedHashSet<>();
        CarverOutput sink = new CarverOutput() {
            public void carve(int x, int y, int z) {
                blocks.add(x + " " + y + " " + z);
            }

            public int minY() {
                return -64;
            }

            public int maxY() {
                return 319;
            }
        };
        WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
        random.setLargeFeatureSeed(seed + index, sourceX, sourceZ);
        boolean starts = carver.isStartChunk(random);
        System.out.println("starts " + starts);
        if (starts) {
            // The first ChunkPos is the one the carve clips to, the second is the source the start is drawn in.
            carver.carve(new VerticalAnchor.Context(-64, 384, 63), random,
                new ChunkPos(targetX, targetZ), new ChunkPos(sourceX, sourceZ), sink);
        }
        List<String> sorted = new ArrayList<>(blocks);
        sorted.sort(null);
        Files.write(out, sorted);
        System.out.println("blocks " + blocks.size());
        for (String line : sorted.subList(0, Math.min(5, sorted.size()))) {
            System.out.println("first " + line);
        }
    }

    private static CaveWorldCarver load(Path file) throws Exception {
        JsonObject json = JsonParser.parseString(Files.readString(file)).getAsJsonObject();
        json.remove("type");
        return CaveWorldCarver.MAP_CODEC
            .codec()
            .parse(JsonOps.INSTANCE, json)
            .getOrThrow(error -> new IllegalStateException(error));
    }

    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        if (args[0].equals("room")) {
            double x = Double.parseDouble(args[1]);
            double y = Double.parseDouble(args[2]);
            double z = Double.parseDouble(args[3]);
            float thickness = Float.parseFloat(args[4]);
            double vertical = Double.parseDouble(args[5]);
            int clipX = Integer.parseInt(args[6]);
            int clipZ = Integer.parseInt(args[7]);
            Path out = Path.of(args[8]);
            double floor = args.length > 9 ? Double.parseDouble(args[9]) : -1.0;
            CaveWorldCarver carver = new CaveWorldCarver(
                4.0f,
                net.minecraft.world.level.levelgen.heightproviders.ConstantHeight.of(VerticalAnchor.absolute(30)),
                net.minecraft.util.valueproviders.ConstantInt.of(1),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                false,
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f));
            Set<String> blocks = new LinkedHashSet<>();
            CarverOutput sink = new CarverOutput() {
                public void carve(int bx, int by, int bz) {
                    blocks.add(bx + " " + by + " " + bz);
                }

                public int minY() {
                    return -64;
                }

                public int maxY() {
                    return 319;
                }
            };
            // The game's skip test is the floor and the ellipsoid in one call; a checker that tests only the
            // floor carves a cylinder and looks right until it is compared against a real carve.
            WorldCarver.CarveSkipChecker checker =
                (dx, dy, dz, height) -> dy <= floor || dx * dx + dy * dy + dz * dz >= 1.0;
            java.lang.reflect.Method room = CaveWorldCarver.class.getDeclaredMethod(
                "createRoom", ChunkPos.class, double.class, double.class, double.class, float.class,
                double.class, CarverOutput.class, WorldCarver.CarveSkipChecker.class);
            room.setAccessible(true);
            room.invoke(carver, new ChunkPos(clipX, clipZ), x, y, z, thickness, vertical, sink, checker);
            List<String> sorted = new ArrayList<>(blocks);
            sorted.sort(null);
            Files.write(out, sorted);
            System.out.println("blocks " + blocks.size());
            for (String line : sorted.subList(0, Math.min(3, sorted.size()))) {
                System.out.println("first " + line);
            }
            return;
        }
        if (args[0].equals("neighbourhood")) {
            // Every source chunk that carves into one target chunk, which is what the mask is: the game's own
            // answer, so a difference in which sources start is visible instead of inferred.
            long seed = Long.parseLong(args[1]);
            int index = Integer.parseInt(args[2]);
            int targetX = Integer.parseInt(args[3]);
            int targetZ = Integer.parseInt(args[4]);
            Path pack = Path.of(args[5]);
            CaveWorldCarver carver = index == 0
                ? load(pack.resolve("carver/cave.json"))
                : load(pack.resolve("carver/cave_extra_underground.json"));
            int total = 0;
            for (int dx = -8; dx <= 8; dx++) {
                for (int dz = -8; dz <= 8; dz++) {
                    int sourceX = targetX + dx;
                    int sourceZ = targetZ + dz;
                    WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
                    random.setLargeFeatureSeed(seed + index, sourceX, sourceZ);
                    if (!carver.isStartChunk(random)) {
                        continue;
                    }
                    Set<String> blocks = new LinkedHashSet<>();
                    CarverOutput sink = new CarverOutput() {
                        public void carve(int bx, int by, int bz) {
                            blocks.add(bx + " " + by + " " + bz);
                        }

                        public int minY() {
                            return -64;
                        }

                        public int maxY() {
                            return 319;
                        }
                    };
                    carver.carve(new VerticalAnchor.Context(-64, 384, 63), random,
                        new ChunkPos(targetX, targetZ), new ChunkPos(sourceX, sourceZ), sink);
                    if (!blocks.isEmpty()) {
                        System.out.println("source " + sourceX + " " + sourceZ + " -> " + blocks.size());
                        total += blocks.size();
                    }
                }
            }
            System.out.println("total " + total);
            return;
        }
        if (args[0].equals("canyon")) {
            // The game's own canyon carve for one source chunk into one target chunk, dumped block by block, the
            // same way the cave modes do it.
            long seed = Long.parseLong(args[1]);
            int sourceX = Integer.parseInt(args[2]);
            int sourceZ = Integer.parseInt(args[3]);
            int targetX = Integer.parseInt(args[4]);
            int targetZ = Integer.parseInt(args[5]);
            Path out = Path.of(args[6]);
            Path pack = Path.of(args[7]);
            JsonObject json = JsonParser.parseString(Files.readString(pack.resolve("carver/canyon.json")))
                .getAsJsonObject();
            json.remove("type");
            CanyonWorldCarver canyon = CanyonWorldCarver.MAP_CODEC
                .codec()
                .parse(JsonOps.INSTANCE, json)
                .getOrThrow(error -> new IllegalStateException(error));
            Set<String> blocks = new LinkedHashSet<>();
            CarverOutput sink = new CarverOutput() {
                public void carve(int bx, int by, int bz) {
                    blocks.add(bx + " " + by + " " + bz);
                }

                public int minY() {
                    return -64;
                }

                public int maxY() {
                    return 319;
                }
            };
            WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
            random.setLargeFeatureSeed(seed, sourceX, sourceZ);
            boolean starts = canyon.isStartChunk(random);
            System.out.println("starts " + starts);
            if (starts) {
                canyon.carve(new VerticalAnchor.Context(-64, 384, 63), random,
                    new ChunkPos(targetX, targetZ), new ChunkPos(sourceX, sourceZ), sink);
            }
            List<String> sorted = new ArrayList<>(blocks);
            sorted.sort(null);
            Files.write(out, sorted);
            System.out.println("blocks " + blocks.size());
            return;
        }
        if (args[0].equals("logdraws")) {
            // The game's own draw sequence for one source chunk, logged as it happens. Everything else in this
            // file reimplements the draws; this does not.
            long seed = Long.parseLong(args[1]);
            int index = Integer.parseInt(args[2]);
            int sourceX = Integer.parseInt(args[3]);
            int sourceZ = Integer.parseInt(args[4]);
            Path pack = Path.of(args[5]);
            CaveWorldCarver carver = index == 0
                ? load(pack.resolve("carver/cave.json"))
                : load(pack.resolve("carver/cave_extra_underground.json"));
            WorldgenRandom real = new WorldgenRandom(new LegacyRandomSource(0L));
            real.setLargeFeatureSeed(seed + index, sourceX, sourceZ);
            RandomSource logged = (RandomSource) Proxy.newProxyInstance(
                RandomSource.class.getClassLoader(),
                new Class<?>[] {RandomSource.class},
                (obj, method, margs) -> {
                    Object result = method.invoke(real, margs);
                    String name = method.getName();
                    if (name.startsWith("next") || name.equals("consumeCount")) {
                        String call = margs != null && margs.length > 0 ? name + "(" + margs[0] + ")" : name;
                        System.out.println("draw " + call + " = " + result);
                    }
                    return result;
                });
            System.out.println("starts " + carver.isStartChunk(logged));
            CarverOutput sink = new CarverOutput() {
                public void carve(int bx, int by, int bz) {}

                public int minY() {
                    return -64;
                }

                public int maxY() {
                    return 319;
                }
            };
            carver.carve(new VerticalAnchor.Context(-64, 384, 63), logged,
                new ChunkPos(sourceX, sourceZ), new ChunkPos(sourceX, sourceZ), sink);
            return;
        }
        if (args[0].equals("walk")) {
            long seed = Long.parseLong(args[1]);
            double x = Double.parseDouble(args[2]);
            double y = Double.parseDouble(args[3]);
            double z = Double.parseDouble(args[4]);
            double horizontal = Double.parseDouble(args[5]);
            double vertical = Double.parseDouble(args[6]);
            float thickness = Float.parseFloat(args[7]);
            float yaw = Float.parseFloat(args[8]);
            float pitch = Float.parseFloat(args[9]);
            int steps = Integer.parseInt(args[10]);
            double startVertical = Double.parseDouble(args[11]);
            Path out = Path.of(args[12]);
            int clipX = args.length > 13 ? Integer.parseInt(args[13]) : (int) Math.floor(x / 16.0);
            int clipZ = args.length > 14 ? Integer.parseInt(args[14]) : (int) Math.floor(z / 16.0);
            CaveWorldCarver carver = new CaveWorldCarver(
                4.0f,
                net.minecraft.world.level.levelgen.heightproviders.ConstantHeight.of(VerticalAnchor.absolute(30)),
                net.minecraft.util.valueproviders.ConstantInt.of(steps),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                false,
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f),
                net.minecraft.util.valueproviders.ConstantFloat.of(1.0f));
            Set<String> blocks = new LinkedHashSet<>();
            CarverOutput sink = new CarverOutput() {
                public void carve(int bx, int by, int bz) {
                    blocks.add(bx + " " + by + " " + bz);
                }

                public int minY() {
                    return -64;
                }

                public int maxY() {
                    return 319;
                }
            };
            WorldCarver.CarveSkipChecker checker = (dx, dy, dz, height) -> false;
            java.lang.reflect.Method tunnel = CaveWorldCarver.class.getDeclaredMethod(
                "createTunnel",
                ChunkPos.class, long.class, double.class, double.class, double.class, double.class,
                double.class, float.class, float.class, float.class, int.class, int.class, double.class,
                CarverOutput.class, WorldCarver.CarveSkipChecker.class);
            tunnel.setAccessible(true);
            tunnel.invoke(carver, new ChunkPos(clipX, clipZ), seed, x, y, z, horizontal, vertical, thickness, yaw,
                pitch, 0, steps, startVertical, sink, checker);
            List<String> sorted = new ArrayList<>(blocks);
            sorted.sort(null);
            Files.write(out, sorted);
            System.out.println("blocks " + blocks.size());
            for (String line : sorted.subList(0, Math.min(3, sorted.size()))) {
                System.out.println("first " + line);
            }
            return;
        }
        if (args[0].equals("draws")) {
            long seed = Long.parseLong(args[1]);
            int index = Integer.parseInt(args[2]);
            int sourceX = Integer.parseInt(args[3]);
            int sourceZ = Integer.parseInt(args[4]);
            Path pack = Path.of(args[5]);
            CaveWorldCarver carver = index == 0
                ? load(pack.resolve("carver/cave.json"))
                : load(pack.resolve("carver/cave_extra_underground.json"));
            WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
            random.setLargeFeatureSeed(seed + index, sourceX, sourceZ);
            System.out.println("startFloat " + random.nextFloat() + " probability " + carver.probability());
            int count = carver.count().sample(random);
            System.out.println("count " + count);
            for (int i = 0; i < count; i++) {
                int x = sourceX * 16 + random.nextInt(16);
                int y = carver.y().sample(random, new VerticalAnchor.Context(-64, 384, 63));
                int z = sourceZ * 16 + random.nextInt(16);
                float h = carver.horizontalRadiusMultiplier().sample(random);
                float v = carver.verticalRadiusMultiplier().sample(random);
                float sv = carver.startVerticalRadiusMultiplier().sample(random);
                float floor = carver.floorLevel().sample(random);
                int room = random.nextInt(4);
                System.out.println("start " + i + " " + x + " " + y + " " + z + " " + h + " " + v + " " + sv
                    + " " + floor + " room " + room);
                if (room == 0) {
                    float rv = carver.roomVerticalRadiusMultiplier().sample(random);
                    float rt = 1.0f + random.nextFloat() * 6.0f;
                    System.out.println("room numbers " + rv + " " + rt);
                }
                int tunnels = room == 0 ? 1 + random.nextInt(4) : 1;
                for (int t = 0; t < tunnels; t++) {
                    float yaw = random.nextFloat() * 6.2831855f;
                    float pitch = (random.nextFloat() - 0.5f) / 4.0f;
                    // The game's getThickness always asks nextInt(10) when the weird bias is on, before it
                    // maybe draws two more floats. Leaving that draw out shifts every value after it.
                    float thickness = carver.thickness().sample(random);
                    if (carver.weirdThicknessBias() && random.nextInt(10) == 0) {
                        thickness = thickness * (random.nextFloat() * random.nextFloat() * 3.0f + 1.0f);
                    }
                    int limit = 64;
                    int steps = limit - random.nextInt(limit / 4);
                    long walkSeed = random.nextLong();
                    System.out.println("tunnel yaw " + yaw + " pitch " + pitch + " thickness " + thickness
                        + " steps " + steps + " seed " + walkSeed);
                }
            }
            return;
        }
        if (args[0].equals("single")) {
            single(args);
            return;
        }
        long seed = Long.parseLong(args[0]);
        int targetX = Integer.parseInt(args[1]);
        int targetZ = Integer.parseInt(args[2]);
        Path pack = Path.of(args[3]);
        CaveWorldCarver cave = load(pack.resolve("carver/cave.json"));
        CaveWorldCarver extra = load(pack.resolve("carver/cave_extra_underground.json"));
        System.out.println("range " + cave.getRange());

        Set<String> blocks = new LinkedHashSet<>();
        List<String> starts = new ArrayList<>();
        CarverOutput out = new CarverOutput() {
            public void carve(int x, int y, int z) {
                blocks.add(x + " " + y + " " + z);
            }

            public int minY() {
                return -64;
            }

            public int maxY() {
                return 319;
            }
        };
        VerticalAnchor.Context context = new VerticalAnchor.Context(-64, 384, 63);
        WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
        CaveWorldCarver[] carvers = { cave, extra };
        for (int dx = -8; dx <= 8; dx++) {
            for (int dz = -8; dz <= 8; dz++) {
                ChunkPos source = new ChunkPos(targetX + dx, targetZ + dz);
                for (int index = 0; index < carvers.length; index++) {
                    random.setLargeFeatureSeed(seed + index, source.x(), source.z());
                    if (!carvers[index].isStartChunk(random)) {
                        continue;
                    }
                    int before = blocks.size();
                    carvers[index].carve(context, random, new ChunkPos(targetX, targetZ), source, out);
                    if (starts.size() < 12 && blocks.size() > before) {
                        starts.add(index + " " + source.x() + " " + source.z());
                    }
                }
            }
        }
        System.out.println("blocks " + blocks.size());
        if (args.length > 4) {
            List<String> sorted = new ArrayList<>(blocks);
            sorted.sort(null);
            Files.write(Path.of(args[4]), sorted);
        }
        System.out.println("carves that reached the chunk " + starts.size());
        for (String line : starts) {
            System.out.println("carve " + line);
        }
        int[] slabs = new int[25];
        for (String block : blocks) {
            int y = Integer.parseInt(block.split(" ")[1]);
            int slab = Math.max(0, Math.min(24, (y + 64) / 16));
            slabs[slab]++;
        }
        for (int slab = 0; slab < 25; slab++) {
            if (slabs[slab] > 0) {
                System.out.println("slab y " + (slab * 16 - 64) + ": " + slabs[slab]);
            }
        }
    }
}
