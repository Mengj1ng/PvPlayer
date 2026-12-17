// SPDX-License-Identifier: AGPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;

// The verified digest identifies a partial download even if a release asset
// is replaced without changing its name. Only a verified file becomes an EXE.
internal static class Transfer {
    internal sealed class Reply : IDisposable {
        public Stream Body;
        public int Status;
        public string Range;
        public long Length;
        public void Dispose() { Body.Dispose(); }
    }

    static bool Valid(Stream data, long size, string digest) {
        if (data.Length != size) return false;
        data.Position = 0;
        using (var sha = SHA256.Create()) {
            var hex = BitConverter.ToString(sha.ComputeHash(data)).Replace("-", "").ToLowerInvariant();
            return digest == "sha256:" + hex;
        }
    }

    static bool Transient(WebException error) {
        var response = error.Response as HttpWebResponse;
        if (response != null) {
            int status = (int)response.StatusCode;
            return (status == 408 || status >= 500) && response.Headers["Retry-After"] == null;
        }
        switch (error.Status) {
            case WebExceptionStatus.Timeout:
            case WebExceptionStatus.ConnectFailure:
            case WebExceptionStatus.NameResolutionFailure:
            case WebExceptionStatus.ProxyNameResolutionFailure:
            case WebExceptionStatus.ConnectionClosed:
            case WebExceptionStatus.ReceiveFailure:
            case WebExceptionStatus.SendFailure:
            case WebExceptionStatus.KeepAliveFailure:
                return true;
            default: return false;
        }
    }

    internal static void Get(string target, long size, string digest, Func<long, Reply> open,
                             Action<string> report, Action<int> sleep) {
        if (File.Exists(target)) {
            report("verify " + size + " " + size);
            using (var cached = File.OpenRead(target)) {
                if (!Valid(cached, size, digest)) throw new InvalidDataException();
            }
            return;
        }
        var temp = target + "." + digest.Substring(7) + ".part";
        var buffer = new byte[65536];
        using (var file = new FileStream(temp, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None)) {
            if (file.Length > size) file.SetLength(0);
            bool resumed = file.Length > 0;
            int retries = 0;
            for (;;) {
                long offset = file.Length;
                if (offset == size) {
                    report("verify " + size + " " + size);
                    if (Valid(file, size, digest)) break;
                    file.SetLength(0);
                    if (!resumed) throw new InvalidDataException("SHA-256 mismatch");
                    resumed = false;
                    continue;
                }
                report("connect " + offset + " " + size);
                try {
                    using (var response = open(offset)) {
                        if (response.Status == 200) {
                            // A CDN can ignore Range. Never append a complete response.
                            offset = 0;
                        } else if (response.Status != 206 ||
                                   response.Range != "bytes " + offset + "-" + (size - 1) + "/" + size) {
                            throw new InvalidDataException("Unexpected download range");
                        }
                        if (response.Length >= 0 && response.Length != size - offset)
                            throw new InvalidDataException("Incorrect download size");
                        if (offset == 0) file.SetLength(0);
                        file.Position = offset;
                        var clock = Stopwatch.StartNew();
                        long last = offset;
                        double speed = 0;
                        report("progress " + offset + " " + size + " 0");
                        while (file.Position < size) {
                            int n;
                            try { n = response.Body.Read(buffer, 0, buffer.Length); }
                            catch (IOException e) {
                                throw new WebException("Read interrupted", e, WebExceptionStatus.ReceiveFailure, null);
                            }
                            if (n == 0) throw new WebException("Incomplete body", WebExceptionStatus.ConnectionClosed);
                            if (file.Position + n > size) throw new InvalidDataException("Excess download data");
                            file.Write(buffer, 0, n);
                            if (clock.ElapsedMilliseconds < 250 && file.Position < size) continue;
                            double sample = (file.Position - last) / Math.Max(clock.Elapsed.TotalSeconds, .001);
                            speed = speed == 0 ? sample : speed * .65 + sample * .35;
                            last = file.Position;
                            clock.Restart();
                            report("progress " + last + " " + size + " " + (long)speed);
                        }
                    }
                } catch (WebException e) {
                    if (retries >= 3 || !Transient(e)) throw;
                    if (e.Response != null) e.Response.Close();
                    file.Flush();
                    int delay = 2 << retries++;
                    report("retry " + file.Length + " " + size + " " + retries);
                    sleep(delay * 1000);
                }
            }
        }
        File.Move(temp, target);
    }
}
