package io.github.topcu01.cometa;

import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** The core speaks Spanish; the pilot reads Turkish. What is not here is shown as it comes. */
final class Messages {
    private static final String[][] TEXTS = {
        {"Desconectado", "Bağlı değil"},
        {"Conectando", "Bağlanıyor"},
        {"Enlazado", "Bağlandı, görüntü bekleniyor"},
        {"Con vídeo", "Görüntü geliyor"},
        {"Aterrizando", "İniyor"},
        {"Sin vídeo", "Görüntü yok. Neo izin vermiyor; yeniden eşleştirin ya da kapatıp açın."},
        {"Enlace recuperado", "Bağlantı geri geldi, Neo'dan veri bekleniyor"},
        {"El Neo no contesta", "Neo yanıt vermiyor. Wi-Fi bağlantısına bakın ve DJI Fly'ı kapatın."},
        {"Seguro puesto", "Güvenli kip açık. Kalkış için önce kapatın."},
        {"No puede despegar · Está aterrizando", "Kalkamaz: iniyor"},
        {"No puede despegar · Centra", "Kalkamaz: iki çubuğu da bir an bırakın"},
        {"No puede despegar · No llegan", "Kalkamaz: Neo'dan güncel veri gelmiyor"},
        {"No puede despegar · Aún no se conoce", "Kalkamaz: pil durumu henüz bilinmiyor"},
        {"No puede despegar · La batería", "Kalkamaz: pil verisi güncel değil"},
        {"Recuperando el vídeo", "Görüntü toparlanıyor, bekleyin"},
        {"Enlace inestable", "Bağlantı zayıf, düzelmesini bekleyin"},
        {"En vuelo", "Havada"},
        {"Algo ha cambiado", "Durum değişti, Kalk'a yeniden basın"},
        {"El teclado no responde", "Ekran yanıt vermedi, yeniden deneyin"},
        {"Suelta las teclas", "Çubukları bırakıp yeniden deneyin"},
        {"Sin punto de casa", "Kalkış noktası henüz belli değil, GPS bekleniyor"},
        {"GPS débil", "GPS zayıf, uydu bekleniyor"},
        {"No hay nada que aterrizar", "İndirilecek bir şey yok, motorlar duruyor"},
        {"Descenso cancelado", "İniş iptal edildi: sol çubuğu yukarı ittiniz"},
        {"Descenso sin terminar", "İniş bitmedi, motorlar dönüyor: sol çubukla indirin"},
        {"Vuelve a casa · Batería", "Eve dönüyor: pil ancak dönüşe yetiyor"},
        {"Vuelve a casa · Demasiado", "Eve dönüyor: çok uzaklaştı"},
        {"Vuelve a casa · Señal", "Eve dönüyor: bağlantı zayıf"},
        {"Vuelta a casa cancelada", "Eve dönüş durduruldu, kumanda sizde"},
        {"El Neo no ha empezado a volver", "Neo eve dönüşü başlatmadı: siz getirin"},
        {"El Neo ha dejado de volver", "Neo eve dönüşü bıraktı: siz getirin"},
        {"No puede volver a casa · GPS", "Eve dönemez: GPS zayıf. Siz getirin ya da İNDİR."},
        {"No puede volver a casa · La batería", "Eve dönemez: pil yolu çıkarmıyor. İNDİR."},
        {"No puede volver a casa · Los motores", "Eve dönemez: motorlar duruyor"},
        {"No puede volver a casa · Quita", "Eve dönemez: çubukları bir an bırakıp yeniden deneyin"},
        {"No puede volver a casa", "Eve dönemez: Neo kalkış noktasını kaydetmedi"},
        {"El dron ha rechazado el despegue", "Neo kalkışı reddetti"},
    };
    private static final Pattern BATTERY = Pattern.compile("^Batería al (\\d+) %.*?(\\d+) %$");

    static String turkish(String text) {
        Matcher battery = BATTERY.matcher(text);
        if (battery.matches()) {
            return "Pil %" + battery.group(1) + ". Kalkış için %" + battery.group(2) + " üzerinde olmalı.";
        }
        for (String[] pair : TEXTS) {
            if (text.startsWith(pair[0])) return pair[1];
        }
        return text;
    }

    private Messages() {}
}
