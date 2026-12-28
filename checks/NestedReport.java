import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.report.ReportPlugin;
import com.ramussoft.report.ReportQueryImpl;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;

// For the fixed synthetic project in nested_report.py only. Rhino is
// used solely for running the original JSSP on this local test file.
class NestedReport {
    public static void main(String[] args) throws Exception {
        MemoryDatabase db = (MemoryDatabase) FileDatabaseFactory.createDatabase(
                Path.of("order.rsf").toFile());
        try {
            var engine = db.getEngine(null);
            var qualifier = ReportPlugin.getReportsQualifier(engine);
            var report = engine.getElement("Ведомость", qualifier.getId());
            var html = new ReportQueryImpl(engine).getHTMLReport(report, new HashMap<>());
            Files.writeString(Path.of("reference.html"), html, StandardOpenOption.CREATE_NEW);
        } finally {
            db.close();
        }
    }
}
