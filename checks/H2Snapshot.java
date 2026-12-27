import com.ramussoft.database.FileDatabaseFactory;
import com.ramussoft.database.MemoryDatabase;
import com.ramussoft.core.impl.FileIEngineImpl;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.sql.Connection;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/**
 * Test oracle for the reference projects, using the original in-memory
 * engine. Do not run this legacy engine on untrusted input. Only fixed
 * statements are sent to H2. It never sees the exported SQL as input.
 */
public class H2Snapshot {
    private static void script(Connection con, Path file) throws Exception {
        try (var s = con.createStatement();
             var rows = s.executeQuery("SCRIPT NOPASSWORDS NOSETTINGS BLOCKSIZE 134217728");
             var out = Files.newBufferedWriter(file, StandardCharsets.UTF_8,
                                                StandardOpenOption.CREATE_NEW)) {
            while (rows.next()) {
                out.write(rows.getString(1));
                out.write("\n");
            }
        }
    }

    public static void main(String[] args) throws Exception {
        var db = (MemoryDatabase) FileDatabaseFactory.createDatabase(Path.of(args[0]).toFile());
        try {
            var engine = db.getEngine(null);
            var impl = (FileIEngineImpl) engine.getDeligate();
            var con = impl.getTemplate().getConnection();
            var dir = Files.createDirectory(Path.of(args[1]));
            script(con, dir.resolve("ramus.sql"));

            // The file engine stores streams outside H2. Simulate the
            // server variant too, using the schema from create[2].sql.
            try (var s = con.createStatement()) {
                s.execute("CREATE TABLE binary_data (\"name\" TEXT NOT NULL, data BYTEA, "
                        + "created_branch_id BIGINT DEFAULT 0 NOT NULL, removed_branch_id BIGINT, "
                        + "PRIMARY KEY (\"name\", created_branch_id))");
            }
            try (var zip = new ZipOutputStream(Files.newOutputStream(
                         dir.resolve("files.zip"), StandardOpenOption.CREATE_NEW));
                 var add = con.prepareStatement("INSERT INTO binary_data(\"name\",data) VALUES(?,?)")) {
                for (String path : engine.getStreamNames()) {
                    byte[] data = engine.getStream(path);
                    if (data == null) throw new IOException("Отсутствует поток проекта");
                    String key = path.startsWith("/") ? path.substring(1) : path;
                    zip.putNextEntry(new ZipEntry(key));
                    zip.write(data);
                    zip.closeEntry();
                    add.setString(1, path);
                    add.setBytes(2, data);
                    add.executeUpdate();
                }
            }
            script(con, dir.resolve("embedded.sql"));
            // Exercise actual H2 column quoting and role tables. Invented
            // values only. No account is created in the DBMS or in Tamus.
            try (var s = con.createStatement()) {
                s.execute("CREATE TABLE users (\"login\" CHAR(60) NOT NULL PRIMARY KEY, "
                        + "\"name\" TEXT NOT NULL, \"password\" CHAR(60) NOT NULL)");
                s.execute("CREATE TABLE groups (group_name CHAR(60) NOT NULL PRIMARY KEY, "
                        + "user_element_id BIGINT)");
                s.execute("CREATE TABLE users_groups (\"login\" CHAR(60) NOT NULL, "
                        + "group_name CHAR(60) NOT NULL, PRIMARY KEY (\"login\",group_name))");
                s.execute("CREATE TABLE group_qualifier_access (group_name CHAR(60) NOT NULL, "
                        + "qualifier_id BIGINT NOT NULL, PRIMARY KEY (group_name,qualifier_id))");
                s.execute("INSERT INTO users VALUES ('test-admin','Владелец','IGNORE-USER-VALUE'),"
                        + "('test-editor','Редактор','IGNORE-USER-VALUE'),"
                        + "('test-reader','Читатель','IGNORE-USER-VALUE')");
                s.execute("INSERT INTO groups(group_name) VALUES ('admin'), ('Модели')");
                s.execute("INSERT INTO users_groups VALUES ('test-admin','admin'), ('test-editor','Модели')");
                s.execute("INSERT INTO group_qualifier_access SELECT 'Модели',QUALIFIER_ID "
                        + "FROM RAMUS_QUALIFIERS WHERE QUALIFIER_SYSTEM=FALSE");
            }
            script(con, dir.resolve("server.sql"));
            // saveToFile advances both geometry counters in the database
            // using nextValue(). It must come after all three snapshots.
            impl.saveToFile(dir.resolve("control.rsf").toFile());
            System.out.println(con.getMetaData().getDatabaseProductVersion());
        } finally {
            db.close();
        }
    }
}
