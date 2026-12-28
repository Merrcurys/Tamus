// Compare the native evaluator with Java Ramus, without a project, plugins
// or network access. Only the constant expressions below are evaluated.
import com.ramussoft.eval.EObject;
import com.ramussoft.eval.Eval;
import com.ramussoft.eval.FunctionFactory;
import com.ramussoft.eval.StandardFunctions;
import java.lang.reflect.Modifier;
import java.util.*;

class EvalContract {
    static SortedMap<String, Integer> registry() {
        var result = new TreeMap<String, Integer>();
        for (var m : StandardFunctions.class.getMethods()) {
            if (m.getReturnType() == EObject.class) result.put(m.getName(), -1);
        }
        // Mirror the filter in FunctionFactory.addNativeClass, including
        // methods with a non-double return value (round and getExponent).
        for (var m : Math.class.getMethods()) {
            if (Modifier.isStatic(m.getModifiers()) && m.getReturnType() != void.class
                    && Arrays.stream(m.getParameterTypes()).allMatch(t -> t == double.class)) {
                result.putIfAbsent(m.getName().toUpperCase(Locale.ROOT), m.getParameterCount());
            }
        }
        return result;
    }

    private static String sample(String name, int arity) {
        return switch (name) {
            case "NUMBER" -> "'Сумма 12 345,25';','";
            case "N" -> "'217'";
            case "S" -> "314";
            case "STRING" -> "4.25;','";
            case "LENGTH" -> "'Я😀'";
            case "SUBSTRING" -> "'проверка';3;6";
            case "NOW" -> "";
            case "MAX", "MIN" -> "-1;4.5;2";
            case "FLOOR", "ROUND", "ABS", "RINT", "SIGNUM" -> "-1.5";
            case "GETEXPONENT" -> "0.125";
            case "IEEEREMAINDER" -> "7;2";
            case "COPYSIGN" -> "3;-2";
            case "NEXTAFTER" -> "1;0";
            case "CLAMP" -> "7;0;5";
            default -> switch (arity) {
                case 0 -> "";
                case 1 -> "0.5";
                case 2 -> "3;4";
                case 3 -> "3;4;5";
                default -> throw new AssertionError(name);
            };
        };
    }

    private static void emit(String name, String args) {
        if (FunctionFactory.getFunction(name) == null) throw new AssertionError(name);
        String expr = name + "(" + args + ")";
        long start = System.currentTimeMillis();
        Object v = new Eval(expr).calculate().getValue();
        String kind, value;
        if (name.equals("NOW") && v instanceof Date date) {
            if (date.getTime() < start || date.getTime() > System.currentTimeMillis()) {
                throw new AssertionError(expr);
            }
            kind = "date"; value = "current";
        } else if (name.equals("RANDOM") && v instanceof Number n) {
            if (!(0 <= n.doubleValue() && n.doubleValue() < 1)) throw new AssertionError(expr);
            kind = "random"; value = "[0,1)";
        } else if (v instanceof Number n && Double.isFinite(n.doubleValue())) {
            kind = "number"; value = Double.toString(n.doubleValue());
        } else if (v instanceof String text) {
            kind = "text"; value = text;
        } else {
            throw new AssertionError(expr);
        }
        System.out.println(name + "\t" + expr + "\t" + kind + "\t" + value);
    }

    public static void main(String[] args) {
        Locale.setDefault(Locale.US);
        registry().forEach((name, arity) -> emit(name, sample(name, arity)));
        emit("NUMBER", "'40'");
        emit("STRING", "2");
        emit("N", "'на 5.3 км';'.'");
        emit("S", "1234.5;','");
        emit("S", "10000000;','");
        emit("S", "1/10000;','");
        emit("MAX", "");
        emit("MIN", "");
        emit("GETEXPONENT", "0");
        emit("GETEXPONENT", "7");
        emit("GETEXPONENT", "-123456789");
        emit("IEEEREMAINDER", "11;2");
        emit("IEEEREMAINDER", "3;0.1");
        emit("IEEEREMAINDER", "(10^16);3");
    }
}
