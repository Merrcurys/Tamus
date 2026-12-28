import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.report.ReportQueryImpl;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;

// Only invoked on the three pinned XML examples in standard_reports.py.
// The JSSP report in the same project is intentionally outside this set.
class StandardReports {
    public static void main(String[] args) throws Exception {
        var db = (MemoryDatabase) FileDatabaseFactory.createDatabase(Path.of(args[0]).toFile());
        try {
            var engine = db.getEngine(null);
            var folder = Path.of(args[1]);
            for (int i = 2; i < args.length; i++) {
                long id = Long.parseLong(args[i]);
                if (id < 767 || id > 769) {
                    throw new IllegalArgumentException("Неверный номер учебного отчёта");
                }
                var report = engine.getElement(id);
                var html = new ReportQueryImpl(engine).getHTMLReport(report, new HashMap<>());
                Files.writeString(folder.resolve(id + ".html"), html, StandardOpenOption.CREATE_NEW);
            }
        } finally {
            db.close();
        }
    }
}
