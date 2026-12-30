// The game's own blocks for three ellipsoids, printed so ours can be diffed against them.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" Ellipsoid
//
// Each shape prints its own parameters, the number of blocks it carved, and then the blocks in the order the
// game carved them. The order matters: the vertical loop runs downwards.

import java.util.ArrayList;
import java.util.List;

import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.chunk.CarverOutput;
import net.minecraft.world.level.levelgen.carver.WorldCarver;

public final class Ellipsoid {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        double[][] shapes = {
            {8.5, 40.5, 8.5, 4.0, 3.0},
            {-3.2, -20.7, 21.9, 6.5, 8.0},
            {16.0, 64.0, 0.0, 2.0, 2.0},
        };
        for (double[] shape : shapes) {
            List<String> positions = new ArrayList<>();
            CarverOutput out = new CarverOutput() {
                public void carve(int x, int y, int z) { positions.add(x + " " + y + " " + z); }
                public int minY() { return -64; }
                public int maxY() { return 319; }
            };
            WorldCarver.carveEllipsoid(new ChunkPos(0, 0), shape[0], shape[1], shape[2], shape[3], shape[4], out,
                (dx, dy, dz, y) -> dx * dx + dy * dy + dz * dz >= 1.0);
            System.out.println("shape " + shape[0] + " " + shape[1] + " " + shape[2] + " " + shape[3] + " " + shape[4] + " count " + positions.size());
            for (String position : positions) {
                System.out.println("  " + position);
            }
        }
    }
}
