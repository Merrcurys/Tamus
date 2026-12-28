// Test-only adapter. Run against the generated sample, never a user project.
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Timestamp;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Objects;
import java.util.TreeSet;
import com.ramussoft.common.Attribute;
import com.ramussoft.common.Engine;
import com.ramussoft.common.Element;
import com.ramussoft.common.PluginFactory;
import com.ramussoft.common.Qualifier;
import com.ramussoft.common.attribute.AttributePlugin;
import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.core.impl.FileIEngineImpl;
import com.ramussoft.core.attribute.simple.FilePersistent;
import com.ramussoft.core.attribute.simple.HTMLPage;
import com.ramussoft.core.attribute.simple.Price;
import com.ramussoft.core.attribute.standard.StandardAttributesPlugin;
import com.ramussoft.chart.core.TableChartPersistent;
import com.ramussoft.idef0.attribute.DFDSName;

class FieldContract {
    static Attribute find(Qualifier q, String name) {
        return q.getAttributes().stream().filter(a -> a.getName().equals(name)).findFirst().orElseThrow();
    }

    static void same(Object actual, Object expected) {
        if (!Objects.equals(actual, expected))
            throw new IllegalStateException("got " + actual + ", expected " + expected);
    }

    static List<String> registry(Engine engine) {
        var plugins = (PluginFactory)engine.getPluginProperty("Core", "PluginFactory");
        var rows = new ArrayList<String>();
        for (var plugin : plugins.getPlugins()) {
            if (plugin instanceof AttributePlugin p)
                rows.add((p.isSystem() ? "system\t" : "user\t") + p.getName() + "." + p.getTypeName());
        }
        rows.sort(null);
        return rows;
    }

    static void verify(Engine engine, String[] args, List<String> registered) throws Exception {
        same(registered, Files.readAllLines(Path.of("checks/ramus_fields.tsv")));
        var q = engine.getQualifierByName("Заказы");
        var a = engine.getElement(Long.parseLong(args[2]));
        var b = engine.getElement(Long.parseLong(args[3]));
        var process = engine.getElement(Long.parseLong(args[4]));
        var title = engine.getAttribute(Long.parseLong(args[5]));
        long first = Long.parseLong(args[6]), second = Long.parseLong(args[7]);
        var checked = new TreeSet<String>();
        for (String line : registered) {
            if (!line.startsWith("user\t")) continue;
            String name = line.substring(5);
            String kind = name.substring(name.indexOf('.') + 1);
            Attribute attr = kind.equals("DFDSName") ? title : find(q, kind);
            var type = attr.getAttributeType();
            same(type.getPluginName() + "." + type.getTypeName(), name);
            switch (name) {
                case "Core.Text" -> same(engine.getAttribute(a, attr), "Мёд, чай & <этап>\nвторая строка");
                case "Core.Long" -> same(engine.getAttribute(a, attr), 9_007_199_254_740_993L);
                case "Core.Double" -> same(engine.getAttribute(a, attr), 3.125);
                case "Core.Currency" -> same(engine.getAttribute(a, attr), 17.25);
                case "Core.Date" -> same(((Timestamp)engine.getAttribute(a, attr)).toInstant(),
                                          Instant.parse("2024-02-29T21:15:40.123Z"));
                case "Core.Boolean" -> same(engine.getAttribute(a, attr), true);
                case "Core.OtherElement" -> same(engine.getAttribute(a, attr), b.getId());
                case "Core.Variant" -> same(engine.getAttribute(a, attr), "Согласовано");
                case "Core.File" -> {
                    var attached = (FilePersistent)engine.getAttribute(a, attr);
                    same(attached.getName(), "План.txt");
                    same(Arrays.equals(attached.getData(), new byte[]{0,-1,1,-128,65}), true);
                }
                case "Core.HTMLText" -> {
                    var html = (HTMLPage)engine.getAttribute(a, attr);
                    same(new String(html.getData(), StandardCharsets.UTF_8), "<p>Проверено &amp; согласовано</p>");
                }
                case "Core.Price" -> {
                    var data = ((Price)engine.getAttribute(a, attr)).getData();
                    same(data.length, 2);
                    var prices = new java.util.TreeMap<String, Double>();
                    for (var item : data)
                        prices.put(item.getStartDate().toLocalDateTime().toLocalDate().toString(), item.getValue());
                    same(prices, java.util.Map.of("2025-01-02", 9.25, "2026-03-04", 10.75));
                }
                case "Core.Table" -> {
                    var rows = StandardAttributesPlugin.getOrderedTableElements(engine, attr, a);
                    same(rows.size(), 2);
                    var fields = engine.getQualifier(rows.get(0).getQualifierId());
                    same(engine.getAttribute(rows.get(0), find(fields, "Товар")), "Масло");
                    same(engine.getAttribute(rows.get(1), find(fields, "Товар")), "Хлеб");
                    same(engine.getAttribute(rows.get(1), find(fields, "Сумма")), 12.);
                }
                case "IDEF0.DFDSName" -> {
                    var value = (DFDSName)engine.getAttribute(process, title);
                    same(value.getShortName(), "Проверить");
                    same(value.getLongName(), "Проверить заказ в отделе");
                }
                case "Chart.Link" -> {
                    same(engine.getAttribute(a, attr), null);
                    same(engine.getAttribute(b, attr), second);
                }
                case "Chart.TableChart" -> {
                    var template = (TableChartPersistent)engine.getAttribute(null, attr);
                    same(template.getOtherElementId(), first);
                }
                default -> throw new IllegalStateException(name);
            }
            same(checked.add(name), true);
            System.out.println("OK " + name);
        }
        same(checked.size(), 15);
        engine.setAttribute(a, find(q, "Text"), "Правка Java");
        engine.setAttribute(a, find(q, "Link"), second);
        engine.setAttribute(b, find(q, "Link"), null);
        var replacement = new TableChartPersistent();
        replacement.setOtherElementId(second);
        engine.setAttribute(null, find(q, "TableChart"), replacement);
        var out = new File(args[1]);
        same(out.exists(), false);
        ((FileIEngineImpl)engine.getDeligate()).saveToFile(out);
    }

    public static void main(String[] args) throws Exception {
        var db = (MemoryDatabase)(args.length == 0 ? FileDatabaseFactory.createDatabase()
                : FileDatabaseFactory.createDatabase(new File(args[0])));
        try {
            var engine = db.getEngine(null);
            var registered = registry(engine);
            if (args.length == 0) registered.forEach(System.out::println);
            else verify(engine, args, registered);
        } finally {
            db.close();
        }
    }
}
