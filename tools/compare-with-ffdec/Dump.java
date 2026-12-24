import com.jpexs.decompiler.flash.*;
import com.jpexs.decompiler.flash.tags.*;
import com.jpexs.decompiler.flash.exporters.modes.ScriptExportMode;
import com.jpexs.decompiler.flash.helpers.*;
import java.io.*;
import java.util.*;
public class Dump {
  static int n=0; static String dir; static boolean as;
  static void walk(Iterable<Tag> tags) throws Exception {
    for (Tag t : tags) {
      if (t instanceof DefineSpriteTag) walk(((DefineSpriteTag)t).getTags());
      if (t instanceof DoActionTag || t instanceof DoInitActionTag) {
        HighlightedTextWriter w = new HighlightedTextWriter(new CodeFormatting(), false);
        if (as) {
          if (t instanceof DoActionTag) ((DoActionTag)t).getActionScriptSource(w, null);
          else ((DoInitActionTag)t).getActionScriptSource(w, null);
        } else {
          if (t instanceof DoActionTag) ((DoActionTag)t).getASMSource(ScriptExportMode.PCODE, w, null);
          else ((DoInitActionTag)t).getASMSource(ScriptExportMode.PCODE, w, null);
        }
        w.finishHilights();
        try (PrintWriter p = new PrintWriter(dir+"/"+String.format("%04d",n)+(as?".as":".pcode"))) { p.print(w.toString()); }
        n++;
      }
    }
  }
  public static void main(String[] a) throws Exception {
    dir=a[1]; as = a.length>2 && a[2].equals("as"); new File(dir).mkdirs();
    SWF swf = new SWF(new BufferedInputStream(new FileInputStream(a[0])), false);
    walk(swf.getTags());
    System.out.println(n+" scripts");
    System.exit(0);
  }
}
