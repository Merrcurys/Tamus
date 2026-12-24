import java.io.*;
import com.ramussoft.database.*;
import com.ramussoft.core.impl.FileIEngineImpl;
class Check {
 public static void main(String[] args)throws Exception{
 MemoryDatabase db=(MemoryDatabase)FileDatabaseFactory.createDatabase(args.length>1?new File(args[1]):null);
 try { var e=db.getEngine(null); if(args.length==1){var q=e.createQualifier();q.setName("TamusModel");com.ramussoft.idef0.IDEF0Plugin.installFunctionAttributes(q,e);} ((FileIEngineImpl)db.getEngine(null).getDeligate()).saveToFile(new File(args[0])); } finally {db.close();}
 }
}
