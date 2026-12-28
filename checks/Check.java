import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;

import com.ramussoft.core.impl.FileIEngineImpl;
import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;

class Check {
    public static void main(String[] args) throws Exception {
        File input = args.length > 1 ? new File(args[1]) : null;
        var db = (MemoryDatabase) FileDatabaseFactory.createDatabase(input);
        try {
            var engine = db.getEngine(null);
            if (args.length == 1) {
                var qualifier = engine.createQualifier();
                qualifier.setName("TamusModel");
                com.ramussoft.idef0.IDEF0Plugin.installFunctionAttributes(qualifier, engine);
            }
            if (args.length == 3) {
                // In the three original teaching examples, the model's
                // qualifier is #9. Check it through the real Java engine.
                String expected = Files.readString(Path.of(args[2]));
                if (!expected.equals(engine.getQualifier(9L).getName())) {
                    throw new AssertionError("Не совпало название модели в Ramus");
                }
            }
            ((FileIEngineImpl) engine.getDeligate()).saveToFile(new File(args[0]));
        } finally {
            db.close();
        }
    }
}
