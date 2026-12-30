// The game's own draw for whether a carver starts in a chunk.
//
// This file is ours: it calls the game's classes, it does not contain any of the game's code. It is compiled
// against the server jar the person running it supplied.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" CarverStarts
//
// It prints, for a few chunks and the first three carver indices, the float the start decision compares against
// the carver's probability. The numbers in ds_noise's and ds-worldgen-vanilla's tests are these.

import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.WorldgenRandom;

public final class CarverStarts {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        long seed = 430752881L;
        int[][] chunks = {{0, 0}, {-1, -1}, {5, -7}, {-21, -21}};
        for (int[] chunk : chunks) {
            for (int index = 0; index < 3; index++) {
                WorldgenRandom random = new WorldgenRandom(new LegacyRandomSource(0L));
                random.setLargeFeatureSeed(seed + index, chunk[0], chunk[1]);
                System.out.println("float " + chunk[0] + " " + chunk[1] + " " + index + " " + random.nextFloat());
            }
        }
    }
}
