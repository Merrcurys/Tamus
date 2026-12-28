import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.report.ReportPlugin;
import com.ramussoft.report.ReportQueryImpl;
import com.ramussoft.report.data.Data;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.regex.Pattern;

// JDK 21 and Rhino 1.7.15. Only the fixed templates created in tests/jssp.rs.
// Uses exact paragraphs including internal spaces, never parses user HTML.
class JsspContract {
    private static List<String> paragraphs(String html) {
        var matcher = Pattern.compile("<p>(.*?)</p>", Pattern.DOTALL).matcher(html);
        var lines = new ArrayList<String>();
        while (matcher.find()) lines.add(matcher.group(1));
        return lines;
    }

    private static void same(Object actual, Object expected) {
        if (!expected.equals(actual))
            throw new AssertionError("Ожидалось «" + expected + "», получено «" + actual + "»");
    }

    public static void main(String[] args) throws Exception {
        var expected = Files.readAllLines(Path.of(args[1]));
        var numbers = Files.readAllLines(Path.of(args[2]));
        same(expected.size(), 5);
        same(numbers.size(), 2);
        MemoryDatabase db = (MemoryDatabase) FileDatabaseFactory.createDatabase(
                Path.of(args[0]).toFile());
        try {
            var engine = db.getEngine(null);
            var rows = new Data(engine).getRows("Продажи");
            // Java can select the documented int overload without ambiguity.
            same(rows.getRow(0).getElementId(), rows.get(0).getElementId());
            same(rows.getRow(1).getElementId(), rows.get(1).getElementId());
            var named = rows.getRow("Отдел");
            same(rows.getRow(named.getElementId()).getName(), "Отдел");
            same(named.getRowsByQuery("Выпуск").getRow(0).getName(), "Заявка");

            long qualifier = ReportPlugin.getReportsQualifier(engine).getId();
            var legacy = paragraphs(new ReportQueryImpl(engine).getHTMLReport(
                    engine.getElement("Контракт", qualifier), new HashMap<>()));
            var portable = paragraphs(new ReportQueryImpl(engine).getHTMLReport(
                    engine.getElement("Позиции", qualifier), new HashMap<>()));
            var rowIds = paragraphs(new ReportQueryImpl(engine).getHTMLReport(
                    engine.getElement("Номера", qualifier), new HashMap<>()));
            // The JS number 0 selects getRow(long) in this Rhino version, so
            // exactly two values are absent. Do not normalize the blanks.
            var ambiguous = new ArrayList<>(expected);
            ambiguous.set(1, expected.get(1).replace(" / Заявка / ", " /  / "));
            ambiguous.set(2, expected.get(2).replace(" / Отдел / ", " /  / "));
            same(legacy, ambiguous);
            int matches = 0;
            for (int i = 0; i < legacy.size(); i++)
                if (legacy.get(i).equals(expected.get(i))) matches++;
            same(matches, 3);
            same(portable, expected);
            same(rowIds, numbers);
            System.out.printf("JSSP Ramus · getRow(int) OK · исходные абзацы %d/5 · get(0) %d/5 · номера и выбор %d/2%n",
                    matches, portable.size(), rowIds.size());
        } finally {
            db.close();
        }
    }
}
