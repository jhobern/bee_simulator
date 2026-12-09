package io.github.jhobern.beesimulator;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceResponse;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

import java.io.IOException;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 28)
public class LocalAssetsTest {
    private final Context context = RuntimeEnvironment.getApplication();
    private final LocalAssets assets = new LocalAssets(context);

    @Test
    public void bundledGameLoadsWithStreamingWasmMimeType() throws IOException {
        WebResourceResponse index = assets.load(Uri.parse(LocalAssets.ENTRY_URL));
        assertEquals("text/html", index.getMimeType());
        try (var reader = new BufferedReader(new InputStreamReader(
                index.getData(), StandardCharsets.UTF_8))) {
            assertTrue(reader.lines().anyMatch(line -> line.contains("id=\"bee_canvas\"")));
        }
        String wasm = Arrays.stream(context.getAssets().list(""))
                .filter(name -> name.endsWith(".wasm")).findFirst().orElseThrow();
        WebResourceResponse module = assets.load(Uri.parse(
                "https://appassets.androidplatform.net/assets/" + wasm));
        assertEquals("application/wasm", module.getMimeType());
        try (var data = module.getData()) {
            assertEquals(0, data.read());
            assertEquals('a', data.read());
            assertEquals('s', data.read());
            assertEquals('m', data.read());
        }
    }

    @Test
    public void externalOriginsAndNonAssetPathsNeverFallThroughToNetwork() {
        for (String url : new String[] {
                "https://example.com/assets/index.html",
                "http://appassets.androidplatform.net/assets/index.html",
                "https://appassets.androidplatform.net:444/assets/index.html",
                "https://user@appassets.androidplatform.net/assets/index.html",
                "https://appassets.androidplatform.net/not-assets/index.html",
                "file:///android_asset/index.html",
                "data:text/html,hello",
                "about:blank"
        }) {
            WebResourceResponse response = assets.load(Uri.parse(url));
            assertNotNull(url, response);
            assertEquals(url, 403, response.getStatusCode());
        }
    }

    @Test
    public void missingAssetsReturnAnErrorInsteadOfTryingTheNetwork() {
        WebResourceResponse response = assets.load(Uri.parse(
                "https://appassets.androidplatform.net/assets/does-not-exist.wasm"));
        assertNotNull(response);
        assertEquals(404, response.getStatusCode());
    }
}
