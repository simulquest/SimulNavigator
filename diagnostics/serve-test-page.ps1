param([int]$Port = 8765, [int]$DurationSeconds = 1200)

# Page locale déterministe, sans réseau externe, pour les tests et mesures RAM.
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Collections.Generic;
public class NavigatorTestPage {
    public static void Serve(int port, int durationSeconds) {
        var server = new TcpListener(IPAddress.Loopback, port);
        server.Start();
        var deadline = DateTime.UtcNow.AddSeconds(durationSeconds);
        var counts = new Dictionary<string, int>();
        try {
            while (DateTime.UtcNow < deadline) {
                if (!server.Pending()) { System.Threading.Thread.Sleep(50); continue; }
                using (var client = server.AcceptTcpClient()) {
                    client.ReceiveTimeout = 3000;
                    using (var stream = client.GetStream()) {
                        var bytes = new byte[8192];
                        var requestBytes = new System.IO.MemoryStream();
                        string request;
                        int headerEnd;
                        do {
                            int count = stream.Read(bytes, 0, bytes.Length);
                            if (count == 0) throw new Exception("Requete HTTP incomplete");
                            requestBytes.Write(bytes, 0, count);
                            request = Encoding.UTF8.GetString(requestBytes.ToArray());
                            headerEnd = request.IndexOf("\r\n\r\n");
                        } while (headerEnd < 0);
                        int contentLength = 0;
                        foreach (string line in request.Substring(0, headerEnd).Split(new string[] { "\r\n" }, StringSplitOptions.None)) {
                            if (line.StartsWith("Content-Length:", StringComparison.OrdinalIgnoreCase)) contentLength = int.Parse(line.Substring(15).Trim());
                        }
                        int headerBytes = Encoding.UTF8.GetByteCount(request.Substring(0, headerEnd + 4));
                        while (requestBytes.Length < headerBytes + contentLength) {
                            int count = stream.Read(bytes, 0, bytes.Length);
                            if (count == 0) throw new Exception("Corps HTTP incomplet");
                            requestBytes.Write(bytes, 0, count);
                        }
                        string route = request.Split(' ')[1];
                        if (route == "/stop") return;
                        if (!route.StartsWith("/count/")) {
                            if (!counts.ContainsKey(route)) counts[route] = 0;
                            counts[route]++;
                        }
                        string name = route.StartsWith("/b") ? "B" : "A";
                        string html = "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\">" +
                            "<title>Test " + name + "</title><style>body{font:20px Segoe UI;margin:40px;background:#eef2f7;color:#172133}</style>" +
                            "<h1>Page de test " + name + "</h1><p>Contenu statique local pour comparer les deux interfaces.</p>" +
                            "<a href=\"/a\">Page A</a> · <a href=\"/b\">Page B</a></html>";
                        string countedRoute = route.StartsWith("/count/") ? route.Substring(6) : "";
                        bool ai = route == "/v1/chat/completions";
                        var body = Encoding.UTF8.GetBytes(ai ? "{\"choices\":[{\"message\":{\"content\":\"Reponse IA de test\"}}]}" : route.StartsWith("/count/") ? (counts.ContainsKey(countedRoute) ? counts[countedRoute] : 0).ToString() : html);
                        var header = Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: " + (ai ? "application/json" : "text/html; charset=utf-8") + "\r\nContent-Length: " + body.Length + "\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
                        stream.Write(header, 0, header.Length);
                        stream.Write(body, 0, body.Length);
                        Console.WriteLine(DateTime.UtcNow.ToString("o") + " " + route);
                    }
                }
            }
        } finally { server.Stop(); }
    }
}
'@
[NavigatorTestPage]::Serve($Port, $DurationSeconds)
