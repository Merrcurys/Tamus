// Test-only adapter to the original engine. No Java files ship with Tamus.
import com.ramussoft.common.Plugin;
import com.ramussoft.common.PluginFactory;
import com.ramussoft.common.attribute.AttributePlugin;
import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;

class Registered {
    public static void main(String[] args) throws Exception {
        MemoryDatabase db = (MemoryDatabase) FileDatabaseFactory.createDatabase();
        try {
            var engine = db.getEngine(null);
            var factory = (PluginFactory) engine.getPluginProperty("Core", "PluginFactory");
            for (Plugin plugin : factory.getPlugins()) {
                String name = plugin.getName();
                if (plugin instanceof AttributePlugin p) {
                    name = "Attribute." + name + "." + p.getTypeName();
                }
                System.out.println(name);
            }
        } finally {
            db.close();
        }
    }
}
