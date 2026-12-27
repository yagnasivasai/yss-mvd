package dev.yss.mvd

import android.app.Activity
import android.content.*
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.*
import android.provider.MediaStore
import android.view.View
import android.widget.*
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import com.yausername.ffmpeg.FFmpeg
import org.json.JSONObject
import java.io.File
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.CancellationException
import java.util.Locale

class MainActivity : Activity() {
    private val worker = Executors.newSingleThreadExecutor()
    private val engine = YoutubeDL.getInstance()
    private lateinit var link: EditText
    private lateinit var title: TextView
    private lateinit var image: ImageView
    private lateinit var mode: Spinner
    private lateinit var quality: Spinner
    private lateinit var status: TextView
    private lateinit var action: Button
    private lateinit var paste: Button
    private lateinit var bar: ProgressBar
    private var info: JSONObject? = null
    private var choices = listOf<Int>()
    private var source = ""
    @Volatile private var running: String? = null
    @Volatile private var cancelled = false
    private fun dp(n: Int) = (resources.displayMetrics.density * n).toInt()
    private fun Spinner.options(labels: List<String>) {
        adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, labels)
    }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xff101827.toInt())
            setPadding(dp(18), dp(20), dp(18), dp(32))
            setOnApplyWindowInsetsListener { v, i ->
                v.setPadding(dp(18), dp(20)+i.systemWindowInsetTop, dp(18), dp(32)+i.systemWindowInsetBottom)
                i
            }
        }
        fun label(value: String, size: Float = 15f) = TextView(this).apply {
            text = value
            textSize = size
            setPadding(0, dp(12), 0, dp(6))
            column.addView(this)
        }
        fun button(value: String, click: () -> Unit) = Button(this).apply {
            text = value
            isAllCaps = false
            setBackgroundColor(0xff116961.toInt())
            setOnClickListener { click() }
            column.addView(this)
        }
        label("YouTube downloader", 24f)
        link = EditText(this).apply {
            hint = "YouTube URL"
            setSingleLine()
            column.addView(this)
        }
        paste = button("Paste and preview") {
            val clipboard = getSystemService(ClipboardManager::class.java)
            link.setText(clipboard.primaryClip?.getItemAt(0)?.text ?: link.text)
            preview()
        }
        link.setOnEditorActionListener { _, _, _ -> preview(); true }
        title = label("", 18f)
        image = ImageView(this).apply {
            visibility = View.GONE
            column.addView(this, -1, dp(150))
        }
        label("Output")
        mode = Spinner(this).apply {
            options(listOf("Video + audio", "Original audio", "MP3 audio", "Separate tracks"))
            column.addView(this)
        }
        label("Quality and estimated size")
        quality = Spinner(this).also { column.addView(it) }
        mode.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            override fun onNothingSelected(parent: AdapterView<*>) {}
            override fun onItemSelected(parent: AdapterView<*>, view: View?, pos: Int, id: Long) = refresh()
        }
        label("Save in   Downloads/YSS")
        bar = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal)
        column.addView(bar)
        status = label("Copy a video link, then tap Paste and preview.")
        action = button("Download") {
            if (running != null) cancel() else if (source != link.text.toString().trim() || info == null) preview() else download()
        }
        setContentView(ScrollView(this).apply { addView(column) })
    }

    private fun refresh() {
        val m = mode.selectedItemPosition
        val seconds = info?.optDouble("duration",0.0) ?: 0.0
        val heights = sortedMapOf<Int, Double>(reverseOrder())
        var audio = 0.0
        val formats = info?.optJSONArray("formats")
        for (i in 0 until (formats?.length() ?: 0)) {
            val f = formats!!.getJSONObject(i)
            if (f.optBoolean("has_drm")) continue
            val bytes = f.optDouble("filesize",0.0).takeIf { it>0 }
                ?: f.optDouble("filesize_approx",0.0).takeIf { it>0 }
                ?: (f.optDouble("tbr",0.0)*125*seconds)
            val silent = f.optString("acodec")=="none"
            val h = f.optInt("height")
            if (f.optString("vcodec")=="none") {
                if (!silent) audio = bytes
            } else if (h>0 && (m!=3 || silent)) heights[h] = if(silent) -bytes else bytes
        }
        choices = when(m) {
            1 -> listOf(0)
            2 -> listOf(128,192,256,320)
            else -> heights.keys.toList()
        }
        quality.options(choices.map { n ->
            val bytes = when(m) {
                1 -> audio
                2 -> seconds*125*n
                else -> heights.getValue(n).let { if(it<0 && audio>0) audio-it else it }
            }
            val name = when(m){1 -> "Source format"; 2 -> "$n kbps"; else -> "${n}p"}
            if(bytes>0) String.format(Locale.US,"%s   ≈ %.1f MB",name,bytes/1e6) else "$name   Size unknown"
        })
        if (m==2) quality.setSelection(1)
        action.isEnabled = running!=null || info==null || choices.isNotEmpty()
    }

    private fun request() = YoutubeDLRequest(source).addOption("--no-playlist").addOption("--no-update")
    private fun launch(message: String, work: (String)->Unit) {
        if (running!=null) return
        val id = java.util.UUID.randomUUID().toString()
        running=id
        cancelled=false
        listOf(link,paste,mode,quality).forEach { it.isEnabled=false }
        action.text="Cancel"
        action.isEnabled=true
        status.text=message
        bar.isIndeterminate=true
        worker.execute {
            val result = runCatching {
                engine.init(applicationContext)
                FFmpeg.getInstance().init(applicationContext)
                checkActive()
                work(id)
            }
            runOnUiThread {
                running=null
                listOf(link,paste,mode,quality).forEach { it.isEnabled=true }
                bar.isIndeterminate=false
                bar.progress=0
                action.text="Download"
                status.text=when {
                    cancelled -> "Cancelled"
                    result.isFailure -> result.exceptionOrNull()?.message?.takeLast(420) ?: "Failed"
                    info==null -> "Paste a link"
                    message=="Loading preview..." -> "Ready"
                    else -> "Saved to Downloads/YSS"
                }
                if(info==null) refresh()
            }
        }
    }
    private fun checkActive() { if(cancelled) throw CancellationException() }
    private fun cancel() {
        val id=running ?: return
        cancelled=true
        status.text="Cancelling..."
        Thread { engine.destroyProcessById(id) }.start()
    }
    private fun preview() {
        if(running!=null) return
        source=link.text.toString().trim()
        info=null
        title.text=""
        image.visibility=View.GONE
        refresh()
        val uri=Uri.parse(source)
        val host=uri.host.orEmpty()
        if(uri.scheme!="https" || !(host=="youtu.be" || host=="youtube.com" || host.endsWith(".youtube.com"))) {
            status.text="Paste an HTTPS YouTube link"
            return
        }
        launch("Loading preview...") { id ->
            val json=JSONObject(engine.execute(request().addOption("--dump-single-json"),id).out)
            val bitmap=runCatching {
                val url=URL(json.getString("thumbnail"))
                require(url.protocol=="https" && url.host.endsWith(".ytimg.com"))
                url.openConnection().apply { connectTimeout=5000; readTimeout=5000 }
                    .getInputStream().use { BitmapFactory.decodeStream(it) }
            }.getOrNull()
            checkActive()
            runOnUiThread {
                info=json
                title.text=json.optString("title")
                if(bitmap!=null){image.setImageBitmap(bitmap);image.visibility=View.VISIBLE}
                refresh()
            }
        }
    }
    private fun download() {
        val m=mode.selectedItemPosition
        val q=choices.getOrNull(quality.selectedItemPosition) ?: return
        val selector=when(m){
            0 -> "bv*[height=$q]+ba/b[height=$q]"
            1 -> "ba"
            2 -> "ba/b"
            else -> "bv[height=$q],ba"
        }
        launch("Downloading...") { id ->
            val dir=File(cacheDir,id)
            check(dir.mkdirs())
            try {
                val req=request().addOption("-f",selector)
                    .addOption("-o",dir.absolutePath+"/%(title).100s [%(id)s].%(format_id)s.%(ext)s")
                    .addOption("--newline")
                if(m==2) req.addOption("-x").addOption("--audio-format","mp3").addOption("--audio-quality","${q}K")
                engine.execute(req,id) { percent,_,_ ->
                    runOnUiThread {
                        if(running==id && !cancelled){
                            bar.isIndeterminate=percent<0
                            bar.progress=percent.toInt()
                            status.text=if(percent>=100)"Finishing..." else "Downloading"
                        }
                    }
                }
                checkActive()
                val files=dir.listFiles().orEmpty().filter { it.isFile && !it.name.endsWith(".part") }
                check(files.size==if(m==3)2 else 1){"Unexpected output files"}
                publish(files)
            } finally { dir.deleteRecursively() }
        }
    }
    private fun publish(files:List<File>){
        val pending=mutableListOf<Uri>()
        try {
            for(file in files){
                checkActive()
                val values=ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME,file.name)
                    put(MediaStore.MediaColumns.RELATIVE_PATH,"Download/YSS")
                    put(MediaStore.MediaColumns.IS_PENDING,1)
                }
                val uri=checkNotNull(contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,values))
                pending.add(uri)
                file.inputStream().use { input ->
                    checkNotNull(contentResolver.openOutputStream(uri)).use { output ->
                        val buffer=ByteArray(65536)
                        while(true){
                            checkActive()
                            val count=input.read(buffer)
                            if(count<0)break
                            output.write(buffer,0,count)
                        }
                    }
                }
            }
            checkActive()
            for(uri in pending) check(contentResolver.update(uri,ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING,0) },null,null)==1)
        }catch(e:Exception){
            pending.forEach { contentResolver.delete(it,null,null) }
            throw e
        }
    }
    override fun onDestroy(){
        cancel()
        worker.shutdown()
        super.onDestroy()
    }
}
