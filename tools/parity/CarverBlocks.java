// The game's own cave walk, block by block.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. The walk itself
// does not touch the carver instance except to recurse, so no level, chunk or generator is needed: a recording
// CarverOutput and a skip checker that never skips are enough to get every block the game would remove.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" CarverBlocks <seed> <x> <y> <z> <thickness> <maxSteps> [startVertical]

import java.lang.reflect.Method;
import net.minecraft.util.valueproviders.ConstantFloat;
import net.minecraft.util.valueproviders.ConstantInt;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.chunk.CarverOutput;
import net.minecraft.world.level.levelgen.carver.CaveWorldCarver;
import net.minecraft.world.level.levelgen.carver.WorldCarver;
import net.minecraft.world.level.levelgen.heightproviders.ConstantHeight;
import net.minecraft.world.level.levelgen.VerticalAnchor;

public final class CarverBlocks {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();

        long seed = Long.parseLong(args[0]);
        double x = Double.parseDouble(args[1]);
        double y = Double.parseDouble(args[2]);
        double z = Double.parseDouble(args[3]);
        float thickness = Float.parseFloat(args[4]);
        int maxSteps = Integer.parseInt(args[5]);
        double startVertical = args.length > 6 ? Double.parseDouble(args[6]) : 1.0;

        CaveWorldCarver carver = new CaveWorldCarver(
                0.15f,
                ConstantHeight.of(VerticalAnchor.absolute(30)),
                ConstantInt.of(maxSteps),
                ConstantFloat.of(1.0f),
                false,
                ConstantFloat.of(1.0f),
                ConstantFloat.of(1.0f),
                ConstantFloat.of(1.0f),
                ConstantFloat.of(1.0f),
                ConstantFloat.of(1.0f));

        CarverOutput out = new CarverOutput() {
            @Override
            public void carve(int bx, int by, int bz) {
                System.out.println("block " + bx + " " + by + " " + bz);
            }

            @Override
            public int minY() {
                return -64;
            }

            @Override
            public int maxY() {
                return 320;
            }
        };
        WorldCarver.CarveSkipChecker checker = (dx, dy, dz, height) -> false;

        Method tunnel = CaveWorldCarver.class.getDeclaredMethod(
                "createTunnel",
                ChunkPos.class,
                long.class,
                double.class,
                double.class,
                double.class,
                double.class,
                double.class,
                float.class,
                float.class,
                float.class,
                int.class,
                int.class,
                double.class,
                CarverOutput.class,
                WorldCarver.CarveSkipChecker.class);
        tunnel.setAccessible(true);
        tunnel.invoke(carver, new ChunkPos(0, 0), seed, x, y, z, 1.0, 1.0, thickness, 0.5f, 0.0f, 0, maxSteps, startVertical, out, checker);
    }
}
