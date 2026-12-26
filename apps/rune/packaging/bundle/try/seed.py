"""seed.py <store> key=value…: writes a closed WebKit store's settings, and prints them all.
With nothing to write it only reads, open or closed."""
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
for pair in sys.argv[2:]:
    k, v = pair.split("=", 1)
    db.execute("INSERT OR REPLACE INTO ItemTable VALUES (?, ?)", (k, v.encode("utf-16-le")))
if sys.argv[2:]:
    db.commit()
print(dict((k, v.decode("utf-16-le")[:40]) for k, v in db.execute("select key, value from ItemTable")))
