import androidx.sqlite.SQLiteConnection;
import androidx.sqlite.SQLiteStatement;
import androidx.sqlite.driver.bundled.BundledSQLiteDriver;

public class CloneConv {
  static String text(SQLiteStatement s, int i) { return s.isNull(i) ? null : s.getText(i); }
  static long num(SQLiteStatement s, int i) { return s.isNull(i) ? 0L : s.getLong(i); }

  public static void main(String[] a) {
    SQLiteConnection c = new BundledSQLiteDriver().open(a[0]);
    try {
      // column names + declared types
      SQLiteStatement ti = c.prepare("PRAGMA table_info(ConversationEntity)");
      java.util.List<String> names = new java.util.ArrayList<>();
      java.util.List<String> types = new java.util.ArrayList<>();
      while (ti.step()) { names.add(ti.getText(1)); types.add(ti.getText(2)); }
      ti.close();

      // first row as template
      SQLiteStatement q = c.prepare("SELECT * FROM ConversationEntity LIMIT 1");
      String[] vals = new String[names.size()];
      long[] nums = new long[names.size()];
      boolean[] isNull = new boolean[names.size()];
      if (q.step()) {
        for (int i = 0; i < names.size(); i++) {
          isNull[i] = q.isNull(i);
          if (types.get(i).contains("INT")) nums[i] = q.isNull(i) ? 0 : q.getLong(i);
          else vals[i] = q.isNull(i) ? null : q.getText(i);
        }
      } else { q.close(); System.out.println("no template row"); return; }
      q.close();

      String newId = "e2e00000-0000-4000-a000-000000000001";
      long now = System.currentTimeMillis();
      StringBuilder cols = new StringBuilder();
      StringBuilder qs = new StringBuilder();
      for (int i = 0; i < names.size(); i++) {
        if (i > 0) { cols.append(','); qs.append(','); }
        cols.append(names.get(i)); qs.append('?');
      }
      SQLiteStatement ins = c.prepare("INSERT INTO ConversationEntity (" + cols + ") VALUES (" + qs + ")");
      for (int i = 0; i < names.size(); i++) {
        String n = names.get(i);
        if (n.equals("id")) { ins.bindText(i + 1, newId); }
        else if (n.equals("title")) { ins.bindText(i + 1, "E2E-test"); }
        else if (n.equals("create_at") || n.equals("update_at")) { ins.bindLong(i + 1, now); }
        else if (types.get(i).contains("INT")) { if (isNull[i]) ins.bindNull(i + 1); else ins.bindLong(i + 1, nums[i]); }
        else { if (vals[i] == null) ins.bindNull(i + 1); else ins.bindText(i + 1, vals[i]); }
      }
      ins.step();
      ins.close();

      SQLiteStatement cnt = c.prepare("SELECT COUNT(*) FROM ConversationEntity");
      cnt.step();
      System.out.println("cloned id=" + newId + " total=" + cnt.getLong(0));
      cnt.close();
    } finally { c.close(); }
  }
}

