import java.io.File;
import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.pb.Function;

// Called only on the synthetic 'order' model after an AT-SPI selection and save.
class BlockTypes {
    public static void main(String[] args) throws Exception {
        int[] values = {Function.TYPE_PROCESS_KOMPLEX, Function.TYPE_PROCESS,
            Function.TYPE_PROCESS_PART, Function.TYPE_OPERATION, Function.TYPE_ACTION};
        for (int i = 0; i < values.length; i++) {
            var file = new File("type-" + i + ".rsf");
            var db = (MemoryDatabase) FileDatabaseFactory.createDatabase(file);
            try {
                var engine = db.getEngine(null);
                var attr = engine.getAttribute(34L);
                var func = engine.getElement(17L);
                var type = engine.getAttribute(func, attr);
                if (!"F_TYPE".equals(attr.getName()) || !"Принять заказ".equals(func.getName())
                        || !Integer.valueOf(values[i]).equals(type))
                    throw new AssertionError(file + " · ожидался тип " + values[i] + ", прочитан " + type);
            } finally {
                db.close();
            }
        }
        System.out.println("Ramus прочитал все пять типов блоков через Engine.getAttribute");
    }
}
