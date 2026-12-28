// Test-only reader for generated fixtures and a copy of the bundled example.
import java.awt.Color;
import java.awt.Font;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Timestamp;
import java.time.Instant;
import java.util.*;

import com.dsoft.pb.idef.elements.ProjectOptions;
import com.dsoft.pb.idef.elements.Status;
import com.dsoft.pb.types.FRectangle;
import com.ramussoft.common.Engine;
import com.ramussoft.core.attribute.simple.ElementListPersistent;
import com.ramussoft.core.attribute.simple.ElementListPropertyPersistent;
import com.ramussoft.core.attribute.simple.HierarchicalPersistent;
import com.ramussoft.core.attribute.simple.IconPersistent;
import com.ramussoft.core.impl.FileIEngineImpl;
import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.eval.FunctionPersistent;
import com.ramussoft.idef0.attribute.*;

class SystemContract {
    record Row(String kind, String table, Map<String, String> fields) {
        static Row parse(String line) {
            var values = line.split("\t");
            var fields = new TreeMap<String, String>();
            for (int i = 2; i < values.length; i++) {
                int pos = values[i].indexOf('=');
                String key = values[i].substring(0, pos);
                if (fields.put(key, values[i].substring(pos + 1)) != null)
                    throw new IllegalStateException(key);
            }
            return new Row(values[0], values[1], fields);
        }

        long id(String key) {
            return Long.parseLong(fields.getOrDefault(key, "-1"));
        }

        void check(String key, Object value) {
            String expected = fields.remove(key);
            String actual = Objects.toString(value);
            if (value instanceof Double) {
                if (Objects.equals(value, Double.valueOf(expected))) return;
            } else if (value instanceof Timestamp date) {
                if (date.toInstant().equals(Instant.parse(expected))) return;
            } else if (value instanceof byte[] data) {
                byte[] bytes = HexFormat.of().parseHex(expected);
                for (int i = 0; i < bytes.length; i++) bytes[i] ^= 0x80;
                if (Arrays.equals(data, bytes)) return;
            } else if (actual.equals(expected)) {
                return;
            }
            throw new IllegalStateException(table + "." + key + ": " + actual + " vs " + expected);
        }

        void verify(Engine engine) {
            var attr = engine.getAttribute(id("ATTRIBUTE_ID"));
            var type = attr.getAttributeType();
            if (!kind.equals(type.getPluginName() + "." + type.getTypeName()))
                throw new IllegalStateException(kind);
            long id = table.equals("element_lists") ? id("ELEMENT1_ID") : id("ELEMENT_ID");
            var elem = id < 0 ? null : Objects.requireNonNull(engine.getElement(id));
            Object value = Objects.requireNonNull(engine.getAttribute(elem, attr), kind);
            switch (kind) {
                case "Core.ElementList" -> {
                    if (elem == null) {
                        var v = (ElementListPropertyPersistent)value;
                        check("QUALIFIER1", v.getQualifier1());
                        check("QUALIFIER2", v.getQualifier2());
                    } else {
                        var v = ((List<?>)value).stream().map(ElementListPersistent.class::cast)
                            .filter(a -> a.getElement2Id() == id("ELEMENT2_ID")).findFirst().orElseThrow();
                        check("ELEMENT1_ID", v.getElement1Id());
                        check("ELEMENT2_ID", v.getElement2Id());
                        check("CONNECTION_TYPE", v.getConnectionType());
                    }
                }
                case "Core.Hierarchical" -> {
                    var v = (HierarchicalPersistent)value;
                    check("PARENT_ELEMENT_ID", v.getParentElementId());
                    check("PREVIOUS_ELEMENT_ID", v.getPreviousElementId());
                    check("ICON_ID", v.getIconId());
                }
                case "Core.Icon" -> {
                    var v = (IconPersistent)value;
                    check("NAME", v.getName());
                    check("ICON", v.getIcon());
                }
                case "Eval.Function" -> {
                    var v = ((List<?>)value).stream().map(FunctionPersistent.class::cast)
                        .filter(a -> a.getQualifierAttributeId() == id("QUALIFIER_ATTRIBUTE_ID"))
                        .findFirst().orElseThrow();
                    check("QUALIFIER_ATTRIBUTE_ID", v.getQualifierAttributeId());
                    check("QUALIFIER_TABLE_ATTRIBUTE_ID", v.getQualifierTableAttributeId());
                    check("FUNCTION", v.getFunction());
                    check("AUTOCHANGE", v.getAutochange());
                }
                case "IDEF0.AnyToAny" -> {
                    var v = ((List<?>)value).stream().map(AnyToAnyPersistent.class::cast)
                        .filter(a -> a.getOtherElement() == id("OTHER_ELEMENT")).findFirst().orElseThrow();
                    check("OTHER_ELEMENT", v.getOtherElement());
                }
                case "IDEF0.Color" -> check("COLOR", ((Color)value).getRGB());
                case "IDEF0.DecompositionType" -> check("TYPE", (Integer)value);
                case "IDEF0.FRectangle" -> {
                    var v = (FRectangle)value;
                    check("X", v.getX());
                    check("Y", v.getY());
                    check("WIDTH", v.getWidth());
                    check("HEIGHT", v.getHeight());
                }
                case "IDEF0.Font" -> {
                    var v = (Font)value;
                    check("NAME", v.getName());
                    check("STYLE", v.getStyle());
                    check("SIZE", v.getSize());
                }
                case "IDEF0.OunerId" -> check("OUNER_ID", (Long)value);
                case "IDEF0.ProjectPreferences" -> {
                    var options = (ProjectOptions)value;
                    if (table.equals("readers")) {
                        var reader = Arrays.stream(options.getReadedModel().getAllReaded())
                            .filter(a -> a.getReader().equals(fields.get("READER")))
                            .findFirst().orElseThrow().getDeligate();
                        check("READER", reader.getReader());
                        check("DATE", reader.getDate());
                    } else {
                        var v = options.getDeligate();
                        check("PROJECT_NAME", v.getProjectName());
                        check("PROJECT_AUTOR", v.getProjectAutor());
                        check("USED_AT", v.getUsedAt());
                        check("DEFINITION", v.getDefinition());
                        check("MODEL_LETTER", v.getModelLetter());
                        check("DIAGRAM_SIZE", v.getDiagramSize());
                        check("TERM_ATTRIBUTE", v.getTermAttribute());
                        check("CREATE_DATE", v.getCreateDate());
                        check("CHANGE_DATE", v.getChangeDate());
                    }
                }
                case "IDEF0.Sector" -> {
                    var v = (SectorPersistent)value;
                    check("CREATE_STATE", v.getCreateState());
                    check("CREATE_POS", v.getCreatePos());
                    check("COLOR", v.getColor());
                    check("FONT_NAME", v.getFontName());
                    check("FONT_SIZE", v.getFontSize());
                    check("FONT_STYLE", v.getFontStyle());
                    check("SHOW_TEXT", v.getShowText());
                    check("ALTERNATIVE_TEXT", v.getAlternativeText());
                    check("TEXT_ALIGMENT", v.getTextAligment());
                    check("STROKE_KIND", v.getStrokeKind());
                    check("STROKE_TYPE", v.getStrokeType());
                    check("STROKE_WIDTH", v.getStrokeWidth());
                    check("STROKE_LINE_JOIN", v.getStrokeLineJoin());
                    check("STROKE_END_CAP", v.getStrokeEndCap());
                    check("STROKE_DASH", v.getStrokeDash());
                    check("STROKE_DASH_PHASE", v.getStrokeDashPhase());
                    check("STROKE_MITER_LIMIT", v.getStrokeMiterLimit());
                }
                case "IDEF0.SectorBorder" -> {
                    var v = (SectorBorderPersistent)value;
                    check("BORDER_TYPE", v.getBorderType());
                    check("CROSSPOINT", v.getCrosspoint());
                    check("FUNCTION", v.getFunction());
                    check("FUNCTION_TYPE", v.getFunctionType());
                    check("TUNNEL_SOFT", v.getTunnelSoft());
                }
                case "IDEF0.SectorPoint" -> {
                    var v = ((List<?>)value).stream().map(SectorPointPersistent.class::cast)
                        .filter(a -> a.getPosition() == id("POSITION")).findFirst().orElseThrow();
                    check("POSITION", v.getPosition());
                    check("POINT_TYPE", v.getPointType());
                    check("X_ORDINATE_ID", v.getXOrdinateId());
                    check("Y_ORDINATE_ID", v.getYOrdinateId());
                    check("X_POSITION", v.getXPosition());
                    check("Y_POSITION", v.getYPosition());
                }
                case "IDEF0.SectorProperties" -> {
                    var v = (SectorPropertiesPersistent)value;
                    check("SHOW_TEXT", v.getShowText());
                    check("SHOW_TILDA", v.getShowTilda());
                    check("TILDA_POS", v.getTildaPos());
                    check("TRANSPARENT", v.getTransparent());
                    check("TEXT_X", v.getTextX());
                    check("TEXT_Y", v.getTextY());
                    check("TEXT_WIDTH", v.getTextWidth());
                    check("TEXT_HIEGHT", v.getTextHieght());
                }
                case "IDEF0.Status" -> {
                    var v = (Status)value;
                    check("TYPE", v.getType());
                    check("OTHER_NAME", v.getAtherName());
                }
                case "IDEF0.TextLabel" -> {
                    var v = ((List<?>)value).stream().map(TextLabelPersistent.class::cast)
                        .filter(a -> a.getPosition() == id("POSITION")).findFirst().orElseThrow();
                    check("POSITION", v.getPosition());
                    check("TEXT", v.getText());
                    check("COLOR", v.getColor());
                    check("FONT_NAME", v.getFontName());
                    check("FONT_STYLE", v.getFontStyle());
                    check("FONT_SIZE", v.getFontSize());
                    check("X", v.getX());
                    check("Y", v.getY());
                    check("WIDTH", v.getWidth());
                    check("HEIGHT", v.getHeight());
                }
                case "IDEF0.Type" -> check("TYPE", (Integer)value);
                case "IDEF0.VisualData" -> check("DATA", (byte[])value);
                default -> throw new IllegalStateException(kind);
            }
            fields.keySet().removeAll(List.of("ELEMENT_ID", "ATTRIBUTE_ID", "VALUE_BRANCH_ID"));
            if (!fields.isEmpty()) throw new IllegalStateException("Unchecked " + fields);
        }
    }

    static void firstReader(Engine engine, long root, long attrId) {
        var attr = engine.getAttribute(attrId);
        var options = (ProjectOptions)engine.getAttribute(engine.getElement(root), attr);
        var readers = options.getReadedModel().getSortReaded(3);
        if (options.getDateCreateDate() == null || options.getDateChangeDate() == null
                || readers.length != 1 || !readers[0].getReader().equals("Анна")
                || !readers[0].getDeligate().getDate().toInstant()
                    .equals(Instant.parse("2024-02-29T00:00:00Z")))
            throw new IllegalStateException("First reader in the legacy sample");
        System.out.println("OK project reader in legacy model");
    }

    public static void main(String[] args) throws Exception {
        var db = (MemoryDatabase)FileDatabaseFactory.createDatabase(new File(args[0]));
        try {
            var engine = db.getEngine(null);
            if (args[1].equals("--first-reader")) {
                firstReader(engine, Long.parseLong(args[2]), Long.parseLong(args[3]));
                return;
            }
            var lines = Files.readAllLines(Path.of(args[2]));
            var totals = new TreeMap<String, Integer>();
            int edits = 0;
            for (String line : lines) {
                var row = Row.parse(line);
                long id = row.id("ELEMENT_ID");
                long attrId = row.id("ATTRIBUTE_ID");
                row.verify(engine);
                totals.merge(row.kind(), 1, Integer::sum);
                if (row.kind().equals("IDEF0.TextLabel")) {
                    var attr = engine.getAttribute(attrId);
                    var elem = engine.getElement(id);
                    var notes = (List<?>)engine.getAttribute(elem, attr);
                    ((TextLabelPersistent)notes.get(0)).setText("Проверено в Ramus");
                    engine.setAttribute(elem, attr, notes);
                    edits++;
                }
            }
            if (totals.size() != 19 || edits != 1) throw new IllegalStateException(totals.toString());
            var target = new File(args[1]);
            if (target.exists()) throw new IllegalArgumentException(args[1]);
            ((FileIEngineImpl)engine.getDeligate()).saveToFile(target);
            System.out.println("OK system rows = " + lines.size() + " " + totals);
        } finally {
            db.close();
        }
    }
}
