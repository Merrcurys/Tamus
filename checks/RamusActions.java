// Read the syntax trees only. No dependency resolution, annotation
// processing, target class loading or execution is needed.
import com.sun.source.tree.LiteralTree;
import com.sun.source.tree.MethodInvocationTree;
import com.sun.source.util.JavacTask;
import com.sun.source.util.TreeScanner;
import com.sun.source.util.Trees;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.TreeSet;
import java.util.regex.Pattern;
import javax.tools.ToolProvider;

class RamusActions {
    public static void main(String[] args) throws Exception {
        var base = Path.of(args[0]).toAbsolutePath().normalize();
        var paths = new TreeSet<Path>();
        var includes = Pattern.compile("^include ':(.*?)'$");
        for (String line : Files.readAllLines(base.resolve("settings.gradle"))) {
            var match = includes.matcher(line.strip());
            if (!match.matches() || match.group(1).equals("storage-test")) continue;
            var folder = base.resolve(match.group(1) + "/src/main/java");
            if (!Files.isDirectory(folder)) continue;
            try (var walk = Files.walk(folder)) {
                for (var path : walk.filter(p -> p.toString().endsWith(".java")).toList()) {
                    if (Files.readString(path).contains("ACTION_COMMAND_KEY")) paths.add(path);
                }
            }
        }
        var compiler = ToolProvider.getSystemJavaCompiler();
        try (var manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            var task = (JavacTask) compiler.getTask(null, manager, null, List.of("-proc:none"),
                    null, manager.getJavaFileObjectsFromPaths(paths));
            var positions = Trees.instance(task).getSourcePositions();
            for (var tree : task.parse()) {
                var file = base.relativize(Path.of(tree.getSourceFile().toUri()))
                        .toString().replace('\\', '/');
                var scanner = new TreeScanner<Void, Void>() {
                    @Override
                    public Void visitMethodInvocation(MethodInvocationTree call, Void unused) {
                        var name = call.getMethodSelect().toString();
                        var params = call.getArguments();
                        if ((name.equals("putValue") || name.endsWith(".putValue"))
                                && params.size() == 2
                                && params.get(0).toString().endsWith("ACTION_COMMAND_KEY")) {
                            var pos = positions.getStartPosition(tree, call);
                            var line = tree.getLineMap().getLineNumber(pos);
                            var rhs = params.get(1);
                            String key = rhs instanceof LiteralTree c
                                    ? String.valueOf(c.getValue()) : ":" + rhs;
                            System.out.println(file + "\t" + line + "\t" + key);
                        }
                        return super.visitMethodInvocation(call, unused);
                    }
                };
                scanner.scan(tree, null);
            }
        }
    }
}
