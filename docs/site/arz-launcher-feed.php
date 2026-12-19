<?php
/**
 * Plugin Name: ARZ Launcher Feed (ПРОЕКТ, на сайт ещё НЕ установлен)
 * Лента для лаунчера: GET /api/arz/v1/launcher-feed  (REST сайта живёт под /api/).
 * Публичная, без личных данных, кеш 10 минут, сброс при сохранении статьи или скрипта.
 *
 * news    — статьи Arizona RP (game=arz-rp) из рубрик «Новости» (news) и «Ивенты» (events)
 *           или с метками обновлений (obnovlenija-arizona-rp, zimnee-obnovlenie, obnovlenie);
 * posts   — последние статьи Arizona RP;
 * scripts — последние одобренные версии скриптов (таблица {prefix}arz_script_versions).
 */
defined('ABSPATH') || exit;

const ARZ_LF_UPDATE_TAGS = ['obnovlenija-arizona-rp', 'zimnee-obnovlenie', 'obnovlenie'];

function arz_lf_url($id) {
    return add_query_arg(['utm_source' => 'launcher', 'utm_medium' => 'arz-wiki-launcher'], get_permalink($id));
}

function arz_lf_item($p, $tag = '') {
    return [
        'id'    => (string) $p->ID,
        'title' => html_entity_decode(get_the_title($p), ENT_QUOTES, 'UTF-8'),
        'url'   => arz_lf_url($p->ID),
        'date'  => get_post_time('c', false, $p),
        'image' => (string) get_the_post_thumbnail_url($p, 'medium_large'),
        'tag'   => $tag,
    ];
}

function arz_launcher_feed_build() {
    $base = ['post_type' => 'articles', 'post_status' => 'publish', 'no_found_rows' => true, 'ignore_sticky_posts' => true];
    $game = ['taxonomy' => 'game', 'field' => 'slug', 'terms' => 'arz-rp'];

    $news = get_posts($base + ['numberposts' => 12, 'tax_query' => [
        'relation' => 'AND', $game,
        ['relation' => 'OR',
            ['taxonomy' => 'cat_articles', 'field' => 'slug', 'terms' => ['news', 'events']],
            ['taxonomy' => 'post_tag', 'field' => 'slug', 'terms' => ARZ_LF_UPDATE_TAGS],
        ],
    ]]);
    $news_out = [];
    foreach ($news as $p) {
        $tag = has_term(ARZ_LF_UPDATE_TAGS, 'post_tag', $p) ? 'Обновление'
            : (has_term('events', 'cat_articles', $p) ? 'Ивент' : 'Новость');
        $news_out[] = arz_lf_item($p, $tag);
    }

    $posts_out = array_map('arz_lf_item', get_posts($base + ['numberposts' => 8, 'tax_query' => [$game]]));

    global $wpdb;
    $rows = $wpdb->get_results("SELECT v.post_id, v.version, COALESCE(v.released_at, v.created_at) AS d
        FROM {$wpdb->prefix}arz_script_versions v JOIN {$wpdb->posts} p ON p.ID = v.post_id AND p.post_status = 'publish'
        WHERE v.status = 'approved' AND v.channel = 'release'
        ORDER BY COALESCE(v.approved_at, v.created_at) DESC LIMIT 30");
    $scripts = [];
    foreach ($rows as $r) {
        if (isset($scripts[$r->post_id]) || count($scripts) >= 10) continue;
        $scripts[$r->post_id] = [
            'id' => (string) $r->post_id, 'title' => html_entity_decode(get_the_title($r->post_id), ENT_QUOTES, 'UTF-8'),
            'url' => arz_lf_url($r->post_id), 'version' => $r->version, 'date' => mysql2date('c', $r->d), 'image' => '',
        ];
    }

    return [
        'generated' => current_time('c'),
        'news'      => $news_out,
        'posts'     => $posts_out,
        'scripts'   => array_values($scripts),
        // Фон лаунчера: картинку кладём в /launcher/media/ на нашем сервере (не арт Аризоны). Пусто — обложка свежей новости.
        'background' => get_option('arz_launcher_background', ''),
        // Сезонная тема: auto — снег с декабря по февраль, snow — всегда, none — выключить.
        'theme'     => get_option('arz_launcher_theme', 'auto'),
        'banner'    => ['text' => 'Чат ARZ WIKI в Telegram', 'url' => 'https://t.me/arizona_wiki_chat'],
    ];
}

add_action('rest_api_init', function () {
    register_rest_route('arz/v1', '/launcher-feed', [
        'methods' => 'GET', 'permission_callback' => '__return_true',
        'callback' => function () {
            $data = get_transient('arz_launcher_feed');
            if (!$data) { $data = arz_launcher_feed_build(); set_transient('arz_launcher_feed', $data, 10 * MINUTE_IN_SECONDS); }
            $r = rest_ensure_response($data);
            $r->header('Cache-Control', 'public, max-age=300');
            return $r;
        },
    ]);
});
add_action('save_post_articles', fn() => delete_transient('arz_launcher_feed'));
add_action('save_post_scripts', fn() => delete_transient('arz_launcher_feed'));
