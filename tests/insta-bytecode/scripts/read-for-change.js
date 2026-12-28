const object = { a: { b: { c() {} } }, length: {} };
object.a.b;
object.a.b.d = 1;
object["a"][object.d].e += 1;
object.length.b = 1;
object?.a.b.c();
object.length.c?.();
delete object.a?.b.c;
