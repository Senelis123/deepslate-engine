// Dump the game's own entity type data: name, protocol id, category, size, fire immunity and the
// default attribute values, one line per type, so our registry can be checked against it instead of
// written from memory.
//
// Usage: java -cp "<libraries>:<server jar>:<classes>" EntityProbe

import java.lang.reflect.Field;
import java.util.Map;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeInstance;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;

public final class EntityProbe {
    private static final Field INSTANCES;

    static {
        try {
            INSTANCES = AttributeSupplier.class.getDeclaredField("instances");
            INSTANCES.setAccessible(true);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    private static String attributeName(Holder<Attribute> holder) {
        return holder.unwrapKey().map(ResourceKey::identifier).map(Identifier::toString).orElse("?");
    }

    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();

        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            String name = BuiltInRegistries.ENTITY_TYPE.getKey(type).toString();
            int id = BuiltInRegistries.ENTITY_TYPE.getId(type);
            MobCategory category = type.getCategory();
            StringBuilder line = new StringBuilder();
            line.append("entity\t").append(name)
                .append("\tid=").append(id)
                .append("\tcategory=").append(category.getName())
                .append("\twidth=").append(Float.toString(type.getWidth()))
                .append("\theight=").append(Float.toString(type.getHeight()))
                .append("\tfire_immune=").append(type.fireImmune())
                .append("\tsummonable=").append(type.canSummon())
                .append("\tserializable=").append(type.canSerialize())
                .append("\ttracking_range=").append(type.clientTrackingRange());
            if (DefaultAttributes.hasSupplier(type)) {
                @SuppressWarnings("unchecked")
                EntityType<? extends LivingEntity> living = (EntityType<? extends LivingEntity>) type;
                AttributeSupplier supplier = DefaultAttributes.getSupplier(living);
                @SuppressWarnings("unchecked")
                Map<Holder<Attribute>, AttributeInstance> map =
                    (Map<Holder<Attribute>, AttributeInstance>) INSTANCES.get(supplier);
                line.append("\tattributes=").append(map.size());
                for (Map.Entry<Holder<Attribute>, AttributeInstance> entry : map.entrySet()) {
                    line.append('\t').append(attributeName(entry.getKey())).append('=')
                        .append(Double.toString(entry.getValue().getBaseValue()));
                }
            } else {
                line.append("\tattributes=0");
            }
            System.out.println(line);
        }
        for (Attribute value : BuiltInRegistries.ATTRIBUTE) {
            Holder<Attribute> holder = BuiltInRegistries.ATTRIBUTE.wrapAsHolder(value);
            System.out.println("attribute\t" + attributeName(holder)
                + "\tid=" + BuiltInRegistries.ATTRIBUTE.getId(value));
        }
        for (MobCategory category : MobCategory.values()) {
            System.out.println("category\t" + category.getName()
                + "\tmax_per_chunk=" + category.getMaxInstancesPerChunk()
                + "\tno_despawn_distance=" + category.getNoDespawnDistance()
                + "\tdespawn_distance=" + category.getDespawnDistance()
                + "\tis_friendly=" + category.isFriendly()
                + "\tis_persistent=" + category.isPersistent());
        }
    }
}
