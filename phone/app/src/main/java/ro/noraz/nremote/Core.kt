package ro.noraz.nremote

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** The same code that runs on the PCs (phone/core): link, list, files. */
object Core {
    init { System.loadLibrary("nremote") }

    /** Empty when all is well. */
    @JvmStatic external fun start(context: Context, dir: String, key: String, name: String): String
    @JvmStatic external fun stop()
    /** What an open desktop has to show next; null when there is nothing for a while. */
    @JvmStatic external fun next(): ByteArray?
    @JvmStatic external fun call(question: String): String
}

class Refused(val why: String) : Exception(why)

suspend fun core(op: String, vararg args: Pair<String, Any>): Any = withContext(Dispatchers.IO) {
    val q = JSONObject().put("op", op)
    args.forEach { (k, v) -> q.put(k, v) }
    val a = JSONObject(Core.call(q.toString()))
    if (a.has("err")) throw Refused(a.getString("err"))
    a.get("ok")
}
