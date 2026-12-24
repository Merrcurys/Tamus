import java.io.*;
import com.ramussoft.database.*;
import com.ramussoft.idef0.NDataPluginFactory;
import com.ramussoft.pb.idef.visual.MovingArea;
import com.ramussoft.pb.idef.elements.SectorRefactor;
class Render {
 public static void main(String[] args)throws Exception{
 MemoryDatabase db=(MemoryDatabase)FileDatabaseFactory.createDatabase(new File(args[0]));
 try {
 var e=db.getEngine(null);
 var dp=NDataPluginFactory.getDataPlugin(e.getQualifier(14),e,db.getAccessRules(null));
 var f=dp.getBaseFunction();
 for(int i=0;i<2;i++){
 var a=new MovingArea(dp,f);
 var sr=new SectorRefactor(a);
 sr.loadFromFunction(f,false);
 System.out.println("BLOCKS="+f.getRealChildCount()+" ARROWS="+sr.getSectorsCount());
 if(f.getRealChildCount()==0)break; f=f.getRealChildAt(0);
 System.out.println(f.getName());
 }
 } finally {db.close();}
 Thread.sleep(3500); System.exit(0);
 }
}
