# SPDX-License-Identifier: GPL-3.0-only
"""Probe the shipped legacy URL handler with public, credential-free fixtures."""

import shlex
import subprocess



PROBE = r'''
import java.awt.AWTError;
import java.awt.image.BufferedImage;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.net.URLConnection;
import java.net.UnknownHostException;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import javax.imageio.ImageIO;
import javax.net.ssl.SSLException;

public final class LegacyProbe {
    private static void status(String value) {
        System.out.println("SHEEP_LEGACY_QA " + value);
    }

    public static void main(String[] args) {
        status("probe-started");
        try {
            switch (args[0]) {
                case "skin":
                    // This is a fixed, public Minecraft profile, never the enrolled VM account.
                    URLConnection skin = new URL("http://skins.minecraft.net/MinecraftSkins/Notch.png").openConnection();
                    if (!skin.getClass().getSimpleName().equals("ByteArrayUrlConnection")) {
                        status("skin-handler-not-used");
                        return;
                    }
                    try (InputStream stream = skin.getInputStream()) {
                        BufferedImage image = ImageIO.read(stream);
                        status(image != null && image.getWidth() == 64 && image.getHeight() == 32
                                ? "skin-64x32" : "skin-invalid-image");
                    }
                    break;
                case "cape":
                    // This public fixture is unrelated to any enrolled account.
                    URLConnection cape = new URL("http://www.minecraft.net/cloak/get.jsp?user=jeb_").openConnection();
                    URL texture = cape.getURL();
                    if (!texture.getHost().equals("textures.minecraft.net")) {
                        status("cape-texture-unavailable");
                        return;
                    }
                    try (InputStream stream = cape.getInputStream()) {
                        BufferedImage image = ImageIO.read(stream);
                        status(image != null && image.getWidth() > 0 && image.getHeight() > 0
                                ? "cape-image" : "cape-invalid-image");
                    }
                    break;
                case "join":
                    // Never put an account name, session token, or real server ID on this URL.
                    HttpURLConnection join = (HttpURLConnection) new URL(
                        "http://www.minecraft.net/game/joinserver.jsp"
                        + "?user=SheepQAInvalid&sessionId=invalid-fixture&serverId=0"
                    ).openConnection();
                    URL target = join.getURL();
                    if (!target.getProtocol().equals("https") || !target.getHost().equals("session.minecraft.net")) {
                        status("join-route-mismatch");
                        return;
                    }
                    status("join-rewritten");
                    join.setInstanceFollowRedirects(false);
                    try {
                        int code = join.getResponseCode();
                        status("join-http-" + code);
                        try (InputStream stream = code < 400 ? join.getInputStream() : join.getErrorStream()) {
                            String response = stream == null ? "" : new String(stream.readNBytes(128), StandardCharsets.UTF_8)
                                    .trim().toLowerCase(Locale.ROOT);
                            if ("ok".equals(response))
                                status("join-unexpected-success");
                            else if (response.contains("bad login") || response.contains("invalid session")
                                    || response.contains("invalid credentials") || code == 401 || code == 403)
                                status("join-invalid-rejected");
                            else
                                status("join-body-unclassified");
                        }
                    } finally {
                        join.disconnect();
                    }
                    break;
                default:
                    status("invalid-probe");
            }
        } catch (UnknownHostException error) {
            status("dns-unavailable");
        } catch (SocketTimeoutException error) {
            status("network-timeout");
        } catch (SSLException error) {
            status("tls-failure");
        } catch (FileNotFoundException error) {
            status("http-not-found");
        } catch (IOException error) {
            status("network-io-failure");
        } catch (RuntimeException error) {
            status("handler-error");
        } catch (UnsatisfiedLinkError error) {
            status("native-runtime-unavailable");
        } catch (NoClassDefFoundError error) {
            status("class-runtime-unavailable");
        } catch (ExceptionInInitializerError error) {
            status("class-initializer-failed");
        } catch (AWTError error) {
            status("awt-runtime-unavailable");
        }
    }
}
'''


def exercise(ui, app, mode):
    if app != "sheep":
        raise ValueError("The legacy probe requires the signed-in Sheep QA runtime.")
    try:
        result = ui.shell(f"""
                set -eu
                cd "$HOME/SheepQA"
                test -f .guest-only
                probe=$(mktemp -d "$PWD/legacy-probe.XXXXXXXX")
                trap 'cd /; rm -rf -- "$probe"' EXIT
                cd "$probe"
                rt="$HOME/SheepQA/runtime"
                java="$rt/java17/bin/java"
                jars="$rt/SheepLauncher.app/Contents/MacOS/jars"
                test -x "$java"
                test -f "$jars/NewLaunch.jar" && test -f "$jars/NewLaunchLegacy.jar"
                export DYLD_LIBRARY_PATH="$rt/lib" DYLD_FRAMEWORK_PATH="$rt/lib"
                umask 077
                cat > LegacyProbe.java <<'JAVA'
{PROBE}
JAVA
                "$java" -m jdk.compiler/com.sun.tools.javac.Main LegacyProbe.java >/dev/null 2>&1
                unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS JDK_JAVA_OPTIONS
                printf '%s\\n' 'launcher standard' 'mainClass LegacyProbe' 'onlineFixes true'                     {shlex.quote("param " + mode)} launch > qa-launch-input
                "$java" --add-opens java.base/java.net=ALL-UNNAMED -Djava.awt.headless=true                     -Dsun.net.client.defaultConnectTimeout=9000 -Dsun.net.client.defaultReadTimeout=9000                     -cp "$jars/NewLaunchLegacy.jar:$jars/NewLaunch.jar:." org.prismlauncher.EntryPoint                     < qa-launch-input > qa-launch-probe 2>&1 || true
                sed -En 's/^SHEEP_LEGACY_QA ([a-z0-9-]+)$/\\1/p' qa-launch-probe
            """, timeout=65).splitlines()
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        raise RuntimeError("The guest could not compile or complete the legacy service probe.") from None

    expected = {"skin": "skin-64x32", "cape": "cape-image"}
    if mode == "join":
        if "join-route-mismatch" in result:
            raise AssertionError("The old join URL did not rewrite to the pinned Prism HTTPS host.")
        if "join-unexpected-success" in result:
            raise AssertionError("The legacy join endpoint reported success for fabricated session data.")
        responses = [value for value in result if value.startswith("join-http-") and value[10:].isdigit()]
        if "join-rewritten" in result and responses:
            outcome = ("The service rejected the fabricated session." if "join-invalid-rejected" in result
                       else "The response did not establish an authentication outcome.")
            print(f"Legacy join request used the expected HTTPS route and received HTTP {responses[0][10:]}. {outcome}", flush=True)
            return
    elif expected[mode] in result:
        print(f"Legacy {mode} request returned the expected decoded image through the shipped launcher.", flush=True)
        return
    if set(result).intersection({"skin-invalid-image", "cape-invalid-image", "handler-error"}):
        raise AssertionError(f"The legacy {mode} handler did not return a valid response.")
    reasons = {"dns-unavailable", "network-timeout", "tls-failure", "http-not-found",
               "network-io-failure", "cape-texture-unavailable", "skin-handler-not-used",
               "native-runtime-unavailable", "class-runtime-unavailable", "class-initializer-failed",
               "awt-runtime-unavailable"}
    safe = next((value for value in result if value in reasons), "no-result")
    scope = "after confirming the HTTPS rewrite" if "join-rewritten" in result else "before a valid response"
    raise RuntimeError(f"Legacy {mode} probe blocked {scope} ({safe}).")
