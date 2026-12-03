package com.hanxthvy.swara;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Color;
import android.os.Bundle;
import android.webkit.CookieManager;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;

/**
 * Halaman login memakai WebView sistem. Setelah pengguna masuk, cookie
 * music.youtube.com ditulis ke berkas privat aplikasi; Rust membacanya lalu
 * menyusun sesi sendiri. Tidak ada kata sandi yang lewat tangan kita.
 */
public class Login extends Activity {
    private WebView web;

    public static void buka(Context ctx) {
        Intent i = new Intent(ctx, Login.class);
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        ctx.startActivity(i);
    }

    @Override
    protected void onCreate(Bundle simpan) {
        super.onCreate(simpan);
        web = new WebView(this);
        web.setBackgroundColor(Color.rgb(11, 11, 12));
        web.getSettings().setJavaScriptEnabled(true);
        web.getSettings().setDomStorageEnabled(true);
        web.getSettings().setDatabaseEnabled(true);
        web.getSettings().setLoadWithOverviewMode(true);
        web.getSettings().setUseWideViewPort(true);
        CookieManager.getInstance().setAcceptCookie(true);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, String url) {
                try {
                    java.net.URI u = new java.net.URI(url);
                    String h = u.getHost();
                    if (!"https".equalsIgnoreCase(u.getScheme()) || h == null) {
                        return true;
                    }
                    h = h.toLowerCase(java.util.Locale.ROOT);
                    if (h.equals("google.com") || h.endsWith(".google.com")
                            || h.equals("youtube.com") || h.endsWith(".youtube.com")
                            || h.equals("gstatic.com") || h.endsWith(".gstatic.com")
                            || h.equals("googleusercontent.com")
                            || h.endsWith(".googleusercontent.com")) {
                        return false;
                    }
                } catch (Throwable t) {
                    return true;
                }
                return true;
            }

            @Override
            public void onPageFinished(WebView v, String url) {
                catat();
            }
        });
        web.loadUrl("https://accounts.google.com/ServiceLogin?service=youtube"
                + "&continue=https%3A%2F%2Fmusic.youtube.com");
        setContentView(web);
    }

    private void catat() {
        String c = "";
        try {
            String a = CookieManager.getInstance().getCookie("https://music.youtube.com");
            String b = CookieManager.getInstance().getCookie("https://www.youtube.com");
            if (b != null && !b.isEmpty()) {
                c = b;
            }
            if (a != null && !a.isEmpty()) {
                c = c.isEmpty() ? a : c + "; " + a;
            }
            File f = new File(getFilesDir(), "cookies.txt");
            FileOutputStream o = new FileOutputStream(f, false);
            o.write(c.getBytes("UTF-8"));
            o.flush();
            o.getFD().sync();
            o.close();
        } catch (Exception e) {
            // biarkan: kalau gagal, Rust menganggap belum ada sesi
        }
    }

    /** Dipanggil dari Rust lewat JNI. */
    public static String cookie(Context ctx) {
        try {
            File f = new File(ctx.getFilesDir(), "cookies.txt");
            if (!f.exists()) {
                return "";
            }
            byte[] b = new byte[(int) f.length()];
            FileInputStream i = new FileInputStream(f);
            i.read(b);
            i.close();
            return new String(b, "UTF-8");
        } catch (Exception e) {
            return "";
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        catat();
    }

    /** Hapus sesi lokal dan cookie WebView saat pengguna keluar. */
    public static void logout(Context ctx) {
        try {
            File f = new File(ctx.getFilesDir(), "cookies.txt");
            if (f.exists()) {
                f.delete();
            }
            CookieManager cm = CookieManager.getInstance();
            cm.removeAllCookies(null);
            cm.flush();
        } catch (Throwable t) {
            // tidak ada yang bisa dilakukan dari sini
        }
    }

    @Override
    protected void onDestroy() {
        if (web != null) {
            web.stopLoading();
            web.setWebViewClient(null);
            web.destroy();
            web = null;
        }
        super.onDestroy();
    }
}
