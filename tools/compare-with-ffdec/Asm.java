import com.jpexs.decompiler.flash.action.*;
import com.jpexs.decompiler.flash.action.parser.pcode.*;
import java.nio.file.*;
public class Asm { public static void main(String[] a) throws Exception {
  String src = new String(Files.readAllBytes(Paths.get(a[0])), "UTF-8");
  ActionList l = ASMParser.parse(0, false, src, 8, true, "UTF-8", null);
  byte[] b = Action.actionsToBytes(l, true, 8);
  StringBuilder sb=new StringBuilder(); for (byte x : b) sb.append(String.format("%02x", x)); System.out.println(sb);
  System.exit(0);
}}
