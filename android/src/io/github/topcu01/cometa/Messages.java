package io.github.topcu01.cometa;

import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** The core speaks Spanish; the pilot reads Turkish. A test in
 * crates/android checks that nothing the core can say is missing. */
final class Messages {
    private static final String[][] TEXTS = {
        {"Desconectado", "Bağlı değil"},
        {"Abriendo el enlace", "Bağlanıyor"},
        {"Preparando el enlace", "Bağlanıyor"},
        {"Esperando a que el dron se identifique", "Bağlanıyor, Neo'nun yanıtı bekleniyor"},
        {"Enlazado", "Bağlandı, görüntü bekleniyor"},
        {"Con vídeo", "Görüntü geliyor"},
        {"Aterrizando", "İniyor"},
        {"Sin vídeo", "Görüntü yok: uçmayın. Neo'yu kapatıp açın ya da yeniden eşleştirin."},
        {"Enlace recuperado", "Bağlantı geri geldi, Neo'dan veri bekleniyor"},
        {"El Neo no contesta", "Neo yanıt vermiyor. DJI Fly'ı kapatın, \"Bağlantıyı kes\"e basıp yeniden bağlanın."},
        {"El dron no responde", "Neo yanıt vermiyor. Neo'yu açın, \"Bağlantıyı kes\"e basıp yeniden bağlanın."},
        {"Se ha cortado el enlace", "BAĞLANTI BİTTİ, komut gitmiyor. \"Bağlantıyı kes\"e basıp hemen yeniden bağlanın."},
        {"No se pudo abrir el enlace", "Bağlantı açılamadı. \"Bağlantıyı kes\"e basıp yeniden bağlanın."},
        {"Seguro puesto", "Kalkamaz: önce Güvenli kipi kapatın"},
        {"No puede despegar · Está aterrizando", "Kalkamaz: Neo iniyor, bitmesini bekleyin"},
        {"No puede despegar · Centra", "Kalkamaz: iki çubuğu da bir an bırakın"},
        {"No puede despegar · No llegan", "Kalkamaz: Neo'dan veri gelmiyor. Yaklaşıp bekleyin."},
        {"No puede despegar · Aún no se conoce", "Kalkamaz: pil bilgisini bekleyin"},
        {"No puede despegar · La batería", "Kalkamaz: yeni pil bilgisini bekleyin"},
        {"Este modo de vuelo", "Kalkamaz: bu uçuş kipi kalkışa izin vermiyor"},
        {"Despegue cancelado", "Kalkış iptal: bağlantı koptu. Yaklaşıp yeniden deneyin."},
        {"Demasiado viento", "Rüzgâr çok sert (8 m/sn ve üstü): uçmayın"},
        {"Recuperando el vídeo", "Kalkamaz: görüntünün düzelmesini bekleyin"},
        {"Enlace inestable", "Kalkamaz: bağlantı zayıf. Yaklaşıp bekleyin."},
        {"En vuelo", "Havada"},
        {"Algo ha cambiado", "Durum değişti: KALK'ı yeniden basılı tutun"},
        {"El teclado no responde", "Ekran yanıt vermedi, yeniden deneyin"},
        {"Suelta las teclas", "Çubukları bırakıp yeniden deneyin"},
        {"Sin punto de casa", "Kalkış noktası henüz belli değil: açık alanda bekleyin"},
        {"GPS débil", "GPS zayıf: açık alanda bekleyin"},
        {"No hay nada que aterrizar", "İniş gerekmiyor: motorlar duruyor"},
        {"Descenso cancelado", "İniş iptal: sol çubuğu yukarı ittiniz. İnmek için İNİŞ YAP'a basın."},
        {"Descenso sin terminar", "İniş bitmedi, motorlar dönüyor: sol çubuğu aşağı çekin"},
        {"El dron ha rechazado el despegue · No tiene GPS", "Neo kalkmadı: GPS hazır değil, açık alanda bekleyin."},
        {"El dron ha rechazado el despegue", "Neo kalkmayı reddetti. Kodu not edin:"},
        {"Vuelve a casa · Batería", "Eve dönüyor: pil ancak dönüşe yetiyor"},
        {"Vuelve a casa · Demasiado", "Eve dönüyor: çok uzaklaştı"},
        {"Vuelve a casa · Señal", "Eve dönüyor: bağlantı zayıf"},
        {"Vuelta a casa cancelada", "Eve dönüş durduruldu, kumanda sizde"},
        {"El Neo no ha empezado a volver", "Neo eve dönüşü başlatmadı: siz getirin"},
        {"El Neo ha dejado de volver", "Neo eve dönüşü bıraktı: siz getirin"},
        {"No puede volver a casa · GPS", "Eve dönemez: GPS zayıf. Siz getirin ya da İNİŞ YAP'a basın."},
        {"No puede volver a casa · La batería", "Eve dönemez: pil yetmiyor. İNİŞ YAP'a basın."},
        {"No puede volver a casa · Los motores", "Eve dönemez: motorlar duruyor"},
        {"No puede volver a casa · Quita", "Eve dönemez: çubukları bir an bırakıp yeniden deneyin"},
        {"No puede volver a casa", "Eve dönemez: Neo kalkış noktasını kaydetmedi"},
    };
    private static final Pattern BATTERY = Pattern.compile("^Batería al (\\d+) %.*?(\\d+) %$");

    private static final Pattern CODE = Pattern.compile("\\(0x[0-9a-f]+\\)$");

    static String turkish(String text) {
        Matcher battery = BATTERY.matcher(text);
        if (battery.matches()) {
            return "Pil %" + battery.group(1) + ": kalkamaz, pili şarj edin (%" + battery.group(2) + " üstü gerekli)";
        }
        // The Neo gives a number for its refusal; what it means is not always known.
        Matcher code = CODE.matcher(text);
        for (String[] pair : TEXTS) {
            if (text.startsWith(pair[0])) return code.find() ? pair[1] + " " + code.group() : pair[1];
        }
        return text;
    }

    private Messages() {}
}
