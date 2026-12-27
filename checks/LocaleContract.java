// Test-only adapter for the generated RSF in tests/decimal_copy.rs.
import com.ramussoft.common.Engine;
import com.ramussoft.core.impl.FileIEngineImpl;
import com.ramussoft.core.impl.XmlDates;
import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.eval.EObject;
import com.ramussoft.eval.Eval;
import com.ramussoft.eval.FunctionPersistent;
import com.ramussoft.eval.Util;
import com.ramussoft.localefix.DecimalFormatWithFix;
import java.io.File;
import java.sql.Timestamp;
import java.text.DateFormat;
import java.time.Instant;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import java.util.TimeZone;

class LocaleContract {
    record Sample(String tag, double dot, double comma, String group, String date) {}

    static void same(Object actual, Object expected) {
        if (!Objects.equals(actual, expected))
            throw new AssertionError(Locale.getDefault() + " · " + actual + " != " + expected);
    }

    static long id(String[] args, int i) { return Long.parseLong(args[i]); }

    static void verify(Engine engine, String[] args) throws Exception {
        var order = engine.getElement(id(args, 2));
        var subtotal = engine.getAttribute(id(args, 3));
        var total = engine.getAttribute(id(args, 4));
        var date = (Timestamp)engine.getAttribute(order, engine.getAttribute(id(args, 6)));
        same(date.toInstant(), Instant.parse("2024-02-29T22:15:40.123Z"));
        same(engine.getAttribute(order, subtotal), 3.75);
        same(engine.getAttribute(order, total), 9.375);
        var functions = (List<?>)engine.getAttribute(engine.getElement(id(args, 7)),
                                                     engine.getAttribute(id(args, 8)));
        var column = functions.stream().map(FunctionPersistent.class::cast)
            .filter(f -> f.getQualifierAttributeId() == subtotal.getId()).findFirst().orElseThrow();
        var sum = engine.getCalculateInfo(order.getId(), total.getId());
        var label = engine.getCalculateInfo(order.getId(), id(args, 5));
        var util = Util.getUtils(engine);
        var q = engine.getQualifier(order.getQualifierId());
        for (var sample : List.of(
                new Sample("ru", 1, 1.25, "12 345,67", "29.02.2024"),
                new Sample("ru-RU", 1, 1.25, "12 345,67", "29.02.2024"),
                new Sample("uk-UA", 1, 1.25, "12 345,67", "29.02.24"),
                new Sample("en-US", 1.25, 125, "12,345.67", "2/29/24"),
                new Sample("de-DE", 125, 1.25, "12.345,67", "29.02.24"),
                new Sample("fr-FR", 1, 1.25, "12\u202f345,67", "29/02/2024"),
                new Sample("pl-PL", 1, 1.25, "12\u00a0345,67", "29.02.2024"),
                new Sample("en-GB", 1.25, 125, "12,345.67", "29/02/2024"))) {
            Locale.setDefault(Locale.forLanguageTag(sample.tag()));
            // The original program sets the default before loading Eval.
            // Reset both cached formatters when checking several languages.
            Eval.format = new DecimalFormatWithFix();
            Eval.dateFormat = DateFormat.getDateInstance(DateFormat.SHORT);
            same(new Eval("1.25").calculate().getValue(), sample.dot());
            same(new Eval("1,25").calculate().getValue(), sample.comma());
            same(new Eval("S(1234567/100)").calculate().getValue(), sample.group());
            same(new EObject(date).stringValue(), sample.date());
            var value = new Eval(column.getFunction());
            util.fillAttributes(value, q, order, null, null, null, false);
            same(value.calculate().getValue(), 3.75);
            same(util.createAndFillEval(sum, false).calculate().getValue(), 9.375);
            same(util.createAndFillEval(label, false).calculate().getValue(),
                 "Цена 1.25, скидка " + (sample.dot() == 1.25 ? "0.125" : "0,125"));
            System.out.println("OK " + sample.tag() + " · " + sample.group() + " · " + sample.date());
        }
        // XmlDates serializes the instant in UTC. The short form in
        // formulas is a local date and can cross midnight in either direction.
        Locale.setDefault(Locale.forLanguageTag("ru-RU"));
        var midnight = XmlDates.parse("2024-03-01T00:00:00.000Z");
        for (String zone : List.of("America/Los_Angeles", "UTC", "Europe/Berlin",
                                   "Europe/Moscow", "Asia/Kathmandu", "Pacific/Auckland")) {
            TimeZone.setDefault(TimeZone.getTimeZone(zone));
            Eval.dateFormat = DateFormat.getDateInstance(DateFormat.SHORT);
            String eve = switch (zone) {
                case "America/Los_Angeles", "UTC", "Europe/Berlin" -> "29.02.2024";
                default -> "01.03.2024";
            };
            same(new EObject(date).stringValue(), eve);
            same(new EObject(midnight).stringValue(), zone.equals("America/Los_Angeles") ? "29.02.2024" : "01.03.2024");
            same(XmlDates.format(date), "2024-02-29T22:15:40.123Z");
            System.out.println("OK " + zone + " · " + eve);
        }
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"));
        for (String rejected : List.of("2024-03-01T01:15:40.123+03:00", "2024-02-29T22:15:40Z",
                                       "2024-02-29T22:15:40.123456Z", "2024-02-29")) {
            try {
                XmlDates.parse(rejected);
                throw new AssertionError(rejected);
            } catch (java.text.ParseException expected) {}
        }
        // In the legacy SSS pattern .1 denotes a single millisecond.
        same(XmlDates.format(XmlDates.parse("2024-02-29T22:15:40.1Z")), "2024-02-29T22:15:40.001Z");
    }

    public static void main(String[] args) throws Exception {
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"));
        var db = (MemoryDatabase)FileDatabaseFactory.createDatabase(new File(args[0]));
        try {
            var engine = db.getEngine(null);
            verify(engine, args);
            var out = new File(args[1]);
            same(out.exists(), false);
            ((FileIEngineImpl)engine.getDeligate()).saveToFile(out);
        } finally {
            db.close();
        }
    }
}
