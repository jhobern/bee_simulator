package io.github.jhobern.beesimulator;

import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceResponse;

import androidx.webkit.WebViewAssetLoader;

import java.io.ByteArrayInputStream;
import java.util.Collections;

final class LocalAssets {
    static final String ENTRY_URL = "https://appassets.androidplatform.net/assets/index.html";
    private final WebViewAssetLoader loader;

    LocalAssets(Context context) {
        loader = new WebViewAssetLoader.Builder()
                .addPathHandler("/assets/", new WebViewAssetLoader.AssetsPathHandler(context))
                .build();
    }

    WebResourceResponse load(Uri uri) {
        if (!"https".equals(uri.getScheme())
                || !"appassets.androidplatform.net".equals(uri.getHost())
                || uri.getPort() != -1
                || uri.getUserInfo() != null
                || uri.getPath() == null
                || !uri.getPath().startsWith("/assets/")) {
            return error(403, "Forbidden");
        }
        WebResourceResponse response = loader.shouldInterceptRequest(uri);
        if (response == null || response.getData() == null) {
            return error(404, "Not Found");
        }
        if (uri.getPath().endsWith(".wasm")) {
            response.setMimeType("application/wasm");
        }
        return response;
    }

    private static WebResourceResponse error(int status, String reason) {
        return new WebResourceResponse("text/plain", "UTF-8", status, reason,
                Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
    }
}
