import java.lang.reflect.*;
import java.util.*;
import net.minecraft.world.level.biome.Climate;

//! The biome the game's own parameter list picks, for six climate numbers read from stdin.
//!
//! Usage: `java ... BiomePick < <lines>` where each line is `x y z temperature humidity continentalness erosion
//! depth weirdness` in the game's quantized units, as `ClimateProbe` prints them. One `PICK` line comes back with the
//! winner and its fitness. `OverworldBiomeBuilder.addBiomes` is package-private, so it is reached by reflection.
//!
//! `dripstone_caves` and the other cave biomes are single points with a depth span, so this is also the quickest way
//! to ask where a cave biome's band sits for a given column: feed the same column's cells at several heights.
public final class BiomePick {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.setVersion(net.minecraft.DetectedVersion.BUILT_IN);
        net.minecraft.server.Bootstrap.bootStrap();
        Class<?> builderClass = Class.forName("net.minecraft.world.level.biome.OverworldBiomeBuilder");
        Object builder = builderClass.getDeclaredConstructor().newInstance();
        Method addBiomes = null;
        for (Method m : builderClass.getDeclaredMethods()) if (m.getName().equals("addBiomes")) addBiomes = m;
        addBiomes.setAccessible(true);
        List<Object> points = new ArrayList<>();
        List<String> names = new ArrayList<>();
        java.util.function.Consumer<Object> consumer = pair -> {
            com.mojang.datafixers.util.Pair<?, ?> p = (com.mojang.datafixers.util.Pair<?, ?>) pair;
            points.add(p.getFirst());
            names.add(String.valueOf(p.getSecond()));
        };
        addBiomes.invoke(builder, consumer);
        // read the targets from stdin: x y z
        Scanner in = new Scanner(System.in);
        while (in.hasNextInt()) {
            int x = in.nextInt(), y = in.nextInt(), z = in.nextInt();
            Climate.TargetPoint target = new Climate.TargetPoint(
                in.nextInt(), in.nextInt(), in.nextInt(), in.nextInt(), in.nextInt(), in.nextInt());
            long best = Long.MAX_VALUE;
            String bestName = "?";
            for (int i = 0; i < points.size(); i++) {
                Climate.ParameterPoint point = (Climate.ParameterPoint) points.get(i);
                long fitness = point.fitness(target);
                if (fitness < best) { best = fitness; bestName = names.get(i); }
            }
            System.out.println("PICK " + x + " " + y + " " + z + " " + bestName + " " + best);
        }
    }
}
