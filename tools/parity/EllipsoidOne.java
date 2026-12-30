// One ellipsoid, printed the way ours prints it, so the two can be diffed directly.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" EllipsoidOne <x> <y> <z> <radiusXZ> <radiusY>

import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.chunk.CarverOutput;
import net.minecraft.world.level.levelgen.carver.WorldCarver;

public final class EllipsoidOne {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        double x = Double.parseDouble(args[0]);
        double y = Double.parseDouble(args[1]);
        double z = Double.parseDouble(args[2]);
        double rx = Double.parseDouble(args[3]);
        double ry = Double.parseDouble(args[4]);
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
        WorldCarver.carveEllipsoid(new ChunkPos(0, 0), x, y, z, rx, ry, out, (dx, dy, dz, h) -> false);
    }
}
